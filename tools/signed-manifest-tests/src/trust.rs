// SPDX-License-Identifier: MPL-2.0
//! `NEOTRUST1` (OT-129 rung 2b.1): the hand-laid record, the record's rules,
//! the state changes with the base rule, the choice between two copies, and
//! a power cut at every write. The rules are section 4 of
//! `docs/THINK-2026-12-06-ot129-2b-signed-admission.md`.

use std::sync::LazyLock;

use sha2::{Digest, Sha512};
use signed_manifest_core::envelope::Role;
use signed_manifest_core::root::RootMetadata;
use signed_manifest_core::sign::{sign, sign_rotation};
use signed_manifest_core::trust::{
    Admitted, BASE_OFFSET, CopyId, HEADER_LEN, LiveState, MAX_LEN, MAX_ROTATIONS, MIN_LEN,
    ROOT_OBJECT_LEN, ROTATION_LEN, Record, Refusal, SLOT_LEN, Slot, SlotId, check_step, select,
};
use signed_manifest_core::verify::TrustedRoot;

use crate::oracle;
use crate::tests::{big, release_1, root_a, root_v1, st};

use SlotId::{A, B};

// ---------------------------------------------------------------- fixtures

/// A chain of roots, versions 1 to `LAST`, each signed as 2a signs them.
/// Every version keeps the same two pairs; versions from `EPOCH_2_FROM` on
/// carry policy epoch 2.
const LAST: u32 = 12;
const EPOCH_2_FROM: u32 = 11;

struct Chain {
    root_1: Vec<u8>,
    /// `rotations[i]` leads to version `i + 2`.
    rotations: Vec<Vec<u8>>,
}

fn metadata(version: u32) -> RootMetadata {
    RootMetadata {
        root_version: version,
        policy_epoch: if version >= EPOCH_2_FROM { 2 } else { 1 },
        ..root_v1()
    }
}

static CHAIN: LazyLock<Chain> = LazyLock::new(|| {
    big(|| {
        let pair = root_a();
        // `root_v1()` names release pair 1; building it checks the pair.
        let _ = release_1();
        let root_1 = sign(
            Role::Root,
            &metadata(1).encode(),
            &pair,
            pq_core::mldsa87::Hedge::Deterministic,
            st(),
        )
        .expect("sign root 1");
        let rotations = (2..=LAST)
            .map(|version| {
                sign_rotation(&metadata(version).encode(), &pair, &pair, st()).expect("rotate")
            })
            .collect();
        Chain { root_1, rotations }
    })
});

/// The rotation that leads to `version`.
fn rot(version: u32) -> &'static [u8] {
    &CHAIN.rotations[(version - 2) as usize]
}

/// The rotations that lead from above `from` up to `to`.
fn rots(from: u32, to: u32) -> Vec<&'static [u8]> {
    (from + 1..=to).map(rot).collect()
}

/// The root metadata object at `version`.
fn root_object(version: u32) -> &'static [u8] {
    if version == 1 {
        &CHAIN.root_1
    } else {
        &rot(version)[..ROOT_OBJECT_LEN]
    }
}

fn hash(byte: u8) -> [u8; 64] {
    [byte; 64]
}

fn release(anchor_version: u32, root_version: u32, sequence: u64) -> Admitted {
    Admitted {
        anchor_version,
        root_version,
        sequence,
        manifest_sha512: hash(sequence as u8),
    }
}

fn anchor_of(record: &Record, slot: SlotId) -> Option<u32> {
    record.slot(slot).anchor_version()
}

fn state_of(record: &Record, slot: SlotId) -> Option<LiveState> {
    match record.slot(slot) {
        Slot::Live { state, .. } => Some(*state),
        _ => None,
    }
}

/// Apply a change and check what must hold of every change.
fn step(old: &Record, new: Result<Record, Refusal>) -> Record {
    let new = new.expect("the change is allowed");
    check_step(old, &new).expect("a change keeps the step rules");
    new.check().expect("a change keeps the record's rules");
    assert_eq!(
        Record::decode(&new.encode()).as_ref(),
        Ok(&new),
        "a record survives its own encoding"
    );
    new
}

/// Take a whole update through: placing, placed, trial, good.
fn update(record: &Record, slot: SlotId, admitted: Admitted, pending: &[&[u8]]) -> Record {
    let placing = step(record, record.placing(slot, admitted.anchor_version));
    let placed = step(&placing, placing.placed(slot, admitted, pending));
    let trial = step(&placed, placed.trial(slot));
    step(&trial, trial.good(slot, trial.policy_epoch()))
}

/// Slot A good at anchor 5 and running, slot B good at anchor 3, base 3,
/// rotations 4 and 5 on the chain: the start of the plan's worked example
/// (4.1, "Why X is in the minimum").
fn a5_b3() -> Record {
    let first = Record::first(root_object(3), B, 1, hash(1), 1).expect("first");
    let record = update(&first, A, release(5, 5, 2), &rots(3, 5));
    assert_eq!(
        (anchor_of(&record, A), anchor_of(&record, B)),
        (Some(5), Some(3))
    );
    assert_eq!((record.base_version(), record.chain().len()), (3, 2));
    record
}

// ------------------------------------------------------------ byte oracle

/// The worked example of `docs/THINK-2026-12-07-ot129-2b1-trust-record.md`,
/// laid out by hand. The root objects are rung 2a's fixture objects, which
/// have their own oracle.
fn hand_laid() -> Vec<u8> {
    let mut bytes = Vec::new();
    // Header, 40 bytes.
    bytes.extend_from_slice(b"NEOTRUST1\0"); //  0: magic
    bytes.extend_from_slice(&[0x01, 0x00]); // 10: format version 1
    bytes.extend_from_slice(&[0; 4]); // 12: zero
    bytes.extend_from_slice(&[0x03, 0, 0, 0, 0, 0, 0, 0]); // 16: generation 3
    bytes.extend_from_slice(&[0x05, 0, 0, 0, 0, 0, 0, 0]); // 24: good_sequence 5
    bytes.extend_from_slice(&[0x01, 0, 0, 0]); // 32: policy epoch floor 1
    bytes.push(0x02); // 36: two slots
    bytes.push(0x00); // 37: no rotations on the chain
    bytes.push(0x01); // 38: one pending rotation
    bytes.push(0x00); // 39: zero
    assert_eq!(bytes.len(), 40);
    // Slot A, 88 bytes: good, anchor 1, admitted under root 1, sequence 5.
    bytes.extend_from_slice(&[0x04, 0, 0, 0]); // state good, zero
    bytes.extend_from_slice(&[0x01, 0, 0, 0]); // anchor version 1
    bytes.extend_from_slice(&[0x01, 0, 0, 0]); // admitted under root 1
    bytes.extend_from_slice(&[0; 4]); // zero
    bytes.extend_from_slice(&[0x05, 0, 0, 0, 0, 0, 0, 0]); // sequence 5
    bytes.extend_from_slice(&[0xA5; 64]); // manifest SHA-512
    assert_eq!(bytes.len(), 128);
    // Slot B: placed, anchor 1, admitted under root 2, sequence 7.
    bytes.extend_from_slice(&[0x02, 0, 0, 0]);
    bytes.extend_from_slice(&[0x01, 0, 0, 0]);
    bytes.extend_from_slice(&[0x02, 0, 0, 0]);
    bytes.extend_from_slice(&[0; 4]);
    bytes.extend_from_slice(&[0x07, 0, 0, 0, 0, 0, 0, 0]);
    bytes.extend_from_slice(&[0xB7; 64]);
    assert_eq!(bytes.len(), 216);
    // The base: root version 1. Then the pending rotation to version 2.
    bytes.extend_from_slice(&oracle::root_v1_object());
    assert_eq!(bytes.len(), 10_259);
    bytes.extend_from_slice(&oracle::root_v2_rotation());
    assert_eq!(bytes.len(), 30_345);
    let checksum = Sha512::digest(&bytes);
    bytes.extend_from_slice(&checksum);
    assert_eq!(bytes.len(), 30_409);
    bytes
}

/// The same record, made by the state changes.
fn hand_laid_record() -> Record {
    let first = Record::first(&oracle::root_v1_object(), A, 5, [0xA5; 64], 1).expect("first");
    let placing = step(&first, first.placing(B, 1));
    let admitted = Admitted {
        anchor_version: 1,
        root_version: 2,
        sequence: 7,
        manifest_sha512: [0xB7; 64],
    };
    step(
        &placing,
        placing.placed(B, admitted, &[&oracle::root_v2_rotation()]),
    )
}

/// Recompute the checksum after changing a byte, so a rule is what refuses.
fn reseal(mut bytes: Vec<u8>) -> Vec<u8> {
    let covered = bytes.len() - 64;
    let checksum = Sha512::digest(&bytes[..covered]);
    bytes[covered..].copy_from_slice(&checksum);
    bytes
}

fn with(bytes: &[u8], offset: usize, value: &[u8]) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    bytes[offset..offset + value.len()].copy_from_slice(value);
    reseal(bytes)
}

const SLOT_A: usize = HEADER_LEN;
const SLOT_B: usize = HEADER_LEN + SLOT_LEN;

#[test]
fn the_sizes_are_the_plans() {
    assert_eq!(ROOT_OBJECT_LEN, 10_043);
    assert_eq!(ROTATION_LEN, 20_086);
    assert_eq!((HEADER_LEN, SLOT_LEN, BASE_OFFSET), (40, 88, 216));
    assert_eq!(MIN_LEN, 10_323);
    assert_eq!(MAX_ROTATIONS, 8);
    assert_eq!(MAX_LEN, 171_011);
}

#[test]
fn hand_laid_record_matches_the_encoder_and_the_decoder() {
    let bytes = hand_laid();
    let record = hand_laid_record();
    assert_eq!(
        record.encode(),
        bytes,
        "the encoder writes the hand-laid bytes"
    );
    assert_eq!(Record::decode(&bytes), Ok(record.clone()));

    assert_eq!(record.generation(), 3);
    assert_eq!((record.good_sequence(), record.policy_epoch()), (5, 1));
    assert_eq!(state_of(&record, A), Some(LiveState::Good));
    assert_eq!(state_of(&record, B), Some(LiveState::Placed));
    assert_eq!(record.base(), oracle::root_v1_object());
    assert_eq!(record.chain().len(), 0);
    assert_eq!(
        record.pending().collect::<Vec<_>>(),
        [oracle::root_v2_rotation()]
    );

    // A copy's region may be longer than the record.
    let mut region = bytes.clone();
    region.resize(MAX_LEN, 0xEE);
    assert_eq!(Record::decode_region(&region), Ok(record));
    assert_eq!(Record::decode(&region), Err(Refusal::Malformed));
}

#[test]
fn any_altered_byte_is_refused() {
    let bytes = hand_laid();
    // Every byte of the header and the slots, then a sample of the rest.
    let offsets = (0..BASE_OFFSET + 64)
        .chain((BASE_OFFSET..bytes.len()).step_by(211))
        .chain(bytes.len() - 64..bytes.len());
    for offset in offsets {
        let mut altered = bytes.clone();
        altered[offset] ^= 0x01;
        assert!(Record::decode(&altered).is_err(), "offset {offset}");
    }
    assert_eq!(
        Record::decode(&bytes[..bytes.len() - 1]),
        Err(Refusal::Malformed)
    );
    let mut longer = bytes.clone();
    longer.push(0);
    assert_eq!(Record::decode(&longer), Err(Refusal::Malformed));
    assert_eq!(Record::decode(&[]), Err(Refusal::Malformed));
    assert_eq!(Record::decode(&[0; MIN_LEN]), Err(Refusal::Malformed));
    // A byte changed without the checksum is a torn copy.
    let mut torn = bytes.clone();
    torn[BASE_OFFSET + 100] ^= 0x80;
    assert_eq!(Record::decode(&torn), Err(Refusal::Torn));
}

#[test]
fn the_layout_has_one_encoding() {
    let bytes = hand_laid();
    let malformed = |offset: usize, value: &[u8]| {
        assert_eq!(
            Record::decode(&with(&bytes, offset, value)),
            Err(Refusal::Malformed),
            "offset {offset}"
        );
    };
    malformed(0, b"NEOTRUST2\0");
    malformed(12, &[1]); // a reserved byte
    malformed(39, &[1]);
    malformed(36, &[3]); // three slots
    malformed(37, &[1]); // a count the length does not match
    malformed(38, &[9]);
    malformed(SLOT_A, &[5]); // an unknown state
    malformed(SLOT_A + 1, &[1]); // a slot's reserved bytes
    malformed(SLOT_A + 12, &[1]);
    malformed(SLOT_B + 4, &[0, 0, 0, 0]); // a release with no anchor version
    malformed(SLOT_B + 8, &[0, 0, 0, 0]); // or no root version
    // An empty slot is all zeros; a placing slot has only its anchor.
    malformed(SLOT_B, &[0]);
    malformed(SLOT_B, &[1]);
    // The base must be a root object.
    malformed(BASE_OFFSET, b"X");
    malformed(BASE_OFFSET + 10, &[2]); // the envelope's role: release

    assert_eq!(
        Record::decode(&with(&bytes, 10, &[2, 0])),
        Err(Refusal::Unsupported)
    );
}

#[test]
fn a_record_that_breaks_a_rule_is_not_read() {
    let bytes = hand_laid();
    let inconsistent = |what: &str, bytes: Vec<u8>| {
        assert_eq!(Record::decode(&bytes), Err(Refusal::Inconsistent), "{what}");
    };
    inconsistent("generation 0", with(&bytes, 16, &[0]));
    // Rule 6 alone: slot A placed, with a sequence above good_sequence, so
    // that rule 5 holds of both slots and only "no slot is good" is left.
    let no_good = with(&with(&bytes, SLOT_A, &[2]), SLOT_A + 16, &[6]);
    inconsistent("no good slot", no_good.clone());
    // The same bytes with slot A good again, and good_sequence at its 6,
    // are a record: nothing else in them was wrong.
    assert!(Record::decode(&with(&with(&no_good, SLOT_A, &[4]), 24, &[6])).is_ok());
    inconsistent("a good slot above good_sequence", with(&bytes, 24, &[4]));
    inconsistent("a placed slot not above it", with(&bytes, 24, &[7]));
    inconsistent(
        "an anchor above the admitted root",
        with(&bytes, SLOT_A + 4, &[2]),
    );
    inconsistent(
        "a good slot's root not on the chain",
        with(&bytes, SLOT_A + 8, &[2]),
    );
    inconsistent(
        "a root beyond the pending tip",
        with(&bytes, SLOT_B + 8, &[3]),
    );
    inconsistent("sequence 0", with(&bytes, SLOT_B + 16, &[0]));
    inconsistent(
        "a manifest hash of zeros",
        with(&bytes, SLOT_B + 24, &[0; 64]),
    );

    // Pending rotations with no slot they belong to: make slot B empty.
    let mut no_candidate = bytes.clone();
    no_candidate[SLOT_B..SLOT_B + SLOT_LEN].fill(0);
    inconsistent("pending with no candidate", reseal(no_candidate));

    // The epoch floor below the chain tip's own epoch: the fixture's root 2
    // has epoch 2. Move the rotation from pending to the chain.
    let on_chain = with(&with(&bytes, 37, &[1]), 38, &[0]);
    inconsistent("the floor below the tip's epoch", on_chain.clone());
    // With the floor at 2 the same bytes are a record: slot B's root 2 is
    // on the chain. So the refusal above was the floor's.
    assert!(Record::decode(&with(&on_chain, 32, &[2])).is_ok());

    // A rotation that is not the next version: the fixture's rotation to 2
    // after itself.
    let base = Record::first(root_object(1), A, 5, hash(5), 1).expect("first");
    let record = update(&base, B, release(1, 2, 6), &rots(1, 2));
    let mut twice = record.encode();
    twice.truncate(twice.len() - 64);
    twice.extend_from_slice(rot(2));
    twice.extend_from_slice(&[0; 64]);
    twice[37] = 2;
    inconsistent("a version repeated on the chain", reseal(twice));

    // The base rule's invariant: a slot's anchor below the base. Take a
    // record whose base is root 3 and lower one slot's anchor to 2.
    let rose = a5_b3();
    inconsistent(
        "an anchor below the base",
        with(&rose.encode(), SLOT_B + 4, &[2]),
    );
}

// ----------------------------------------------------------- the fixtures

#[test]
fn the_chain_fixture_verifies_and_a_rotation_starts_with_a_root_object() {
    big(|| {
        let all = rots(1, LAST);
        let root = TrustedRoot::anchor(root_object(1), st()).expect("root 1");
        let tip = root.advance_all(&all, st()).expect("the chain");
        assert_eq!(tip.metadata().root_version, LAST);
        // After the base rises it is the first half of a rotation. That is
        // a root object a kernel can anchor on, and the chain continues.
        let base = TrustedRoot::anchor(root_object(5), st()).expect("root 5 as an anchor");
        assert_eq!(base.metadata().root_version, 5);
        let tip = base.advance_all(&rots(5, LAST), st()).expect("from 5");
        assert_eq!(tip.metadata().root_version, LAST);
    });
}

// --------------------------------------------------------- the first record

#[test]
fn the_first_record_is_one_good_slot_on_its_own_root() {
    let record = Record::first(root_object(3), B, 9, hash(9), 4).expect("first");
    assert_eq!(record.generation(), 1);
    assert_eq!((record.good_sequence(), record.policy_epoch()), (9, 4));
    assert_eq!(*record.slot(A), Slot::Empty);
    assert_eq!(
        *record.slot(B),
        Slot::Live {
            state: LiveState::Good,
            release: Admitted {
                anchor_version: 3,
                root_version: 3,
                sequence: 9,
                manifest_sha512: hash(9),
            },
        }
    );
    assert_eq!(record.base(), root_object(3));
    assert_eq!(
        (
            record.base_version(),
            record.chain().len(),
            record.pending().len()
        ),
        (3, 0, 0)
    );

    let first = |root: &[u8], sequence, epoch| Record::first(root, A, sequence, hash(1), epoch);
    assert_eq!(
        first(root_object(EPOCH_2_FROM), 1, 1),
        Err(Refusal::PolicyEpoch)
    );
    assert!(first(root_object(EPOCH_2_FROM), 1, 2).is_ok());
    assert_eq!(first(root_object(1), 0, 1), Err(Refusal::Rollback));
    assert_eq!(first(rot(2), 1, 1), Err(Refusal::Malformed));
    assert_eq!(
        first(&oracle::release_object(), 1, 1),
        Err(Refusal::Malformed)
    );
}

// ------------------------------------------------------------ the base rule

#[test]
fn anchor_cleared_on_placing() {
    let start = a5_b3();
    let placing = step(&start, start.placing(B, 4));
    // The whole entry is gone: only the state and the incoming anchor.
    assert_eq!(*placing.slot(B), Slot::Placing { anchor_version: 4 });
    let bytes = placing.encode();
    assert_eq!(bytes[SLOT_B..SLOT_B + 8], [1, 0, 0, 0, 4, 0, 0, 0]);
    assert!(
        bytes[SLOT_B + 8..SLOT_B + SLOT_LEN]
            .iter()
            .all(|&byte| byte == 0)
    );
    // The other slot is untouched.
    assert_eq!(placing.slot(A), start.slot(A));
}

#[test]
fn base_does_not_rise_above_the_slot_being_placed() {
    // Relay 751's sequence. A good at 5 and running, B good at 3, base 3.
    // An update for B with anchor 3: the minimum is min(5, 3) = 3, so the
    // base stays, and B is live at 3 without being below it.
    let start = a5_b3();
    let placing = step(&start, start.placing(B, 3));
    assert_eq!(placing.base_version(), 3);
    assert_eq!(placing.chain().len(), 2);
    let placed = step(&placing, placing.placed(B, release(3, 5, 3), &[]));
    assert_eq!((placed.base_version(), anchor_of(&placed, B)), (3, Some(3)));
    assert_eq!(placed.base_holder(), B);
}

#[test]
fn base_rises_only_to_lowest_live_anchor_on_chain() {
    let start = a5_b3();
    // Anchor 5 for B: min(5, 5) = 5, on the chain. The base becomes root 5
    // and both rotations are dropped.
    let to_5 = step(&start, start.placing(B, 5));
    assert_eq!(to_5.base(), root_object(5));
    assert_eq!((to_5.base_version(), to_5.chain().len()), (5, 0));
    // Anchor 4: the base becomes root 4 and rotation 5 stays.
    let to_4 = step(&start, start.placing(B, 4));
    assert_eq!(to_4.base(), root_object(4));
    assert_eq!(to_4.chain().collect::<Vec<_>>(), [rot(5)]);
    // Anchor 9, above everything on the chain: the lowest is A's 5.
    let to_9 = step(&start, start.placing(B, 9));
    assert_eq!((to_9.base_version(), to_9.chain().len()), (5, 0));

    // No other change moves the base.
    let placed = step(&to_4, to_4.placed(B, release(4, 5, 3), &[]));
    let trial = step(&placed, placed.trial(B));
    let good = step(&trial, trial.good(B, 1));
    for record in [&placed, &trial, &good] {
        assert_eq!(record.base(), root_object(4));
    }
}

#[test]
fn an_abandoned_placing_slot_holds_the_base_until_it_is_placed_again() {
    let start = a5_b3();
    let abandoned = step(&start, start.placing(B, 3));
    assert_eq!(abandoned.base_version(), 3);
    // Not bootable, and nothing but another `placing` takes it further.
    assert_eq!(state_of(&abandoned, B), None);
    assert_eq!(abandoned.trial(B), Err(Refusal::SlotState));
    assert_eq!(abandoned.good(B, 1), Err(Refusal::SlotState));
    // The next `placing` clears it, and the base can rise.
    let again = step(&abandoned, abandoned.placing(B, 5));
    assert_eq!(*again.slot(B), Slot::Placing { anchor_version: 5 });
    assert_eq!(again.base_version(), 5);
}

#[test]
fn a_pending_anchor_does_not_move_the_base_until_it_is_on_the_chain() {
    // A good at 1. An update for B built against root 2, which only its
    // own rotation reaches.
    let first = Record::first(root_object(1), A, 1, hash(1), 1).expect("first");
    let placing = step(&first, first.placing(B, 2));
    assert_eq!(placing.base_version(), 1);
    let placed = step(&placing, placing.placed(B, release(2, 2, 2), &rots(1, 2)));
    assert_eq!((placed.chain().len(), placed.pending().len()), (0, 1));
    let trial = step(&placed, placed.trial(B));
    let good = step(&trial, trial.good(B, 1));
    // Marked good: the rotation is on the chain. The base has not moved.
    assert_eq!((good.chain().len(), good.pending().len()), (1, 0));
    assert_eq!(good.base_version(), 1);
    // The next `placing`, for A with anchor 2: min(2, 2) = 2, on the chain.
    let next = step(&good, good.placing(A, 2));
    assert_eq!((next.base_version(), next.chain().len()), (2, 0));
    assert_eq!(next.base(), root_object(2));
}

#[test]
fn placing_refuses_an_anchor_below_the_base_and_a_last_good_slot() {
    let start = a5_b3();
    assert_eq!(start.placing(B, 2), Err(Refusal::AnchorBelowBase));
    assert_eq!(start.placing(B, 0), Err(Refusal::AnchorBelowBase));
    // The slot is being written, or on trial: the other is the only good
    // one, and may not be overwritten.
    let placing = step(&start, start.placing(B, 5));
    assert_eq!(placing.placing(A, 5), Err(Refusal::NoGoodSlot));
    let placed = step(&placing, placing.placed(B, release(5, 5, 3), &[]));
    assert_eq!(placed.placing(A, 5), Err(Refusal::NoGoodSlot));
    let trial = step(&placed, placed.trial(B));
    assert_eq!(trial.placing(A, 5), Err(Refusal::NoGoodSlot));
    // A fresh install: slot B empty. A is the only good slot.
    let first = Record::first(root_object(1), A, 1, hash(1), 1).expect("first");
    assert_eq!(first.placing(A, 1), Err(Refusal::NoGoodSlot));
    assert!(first.placing(B, 1).is_ok());
}

#[test]
fn placed_needs_the_anchor_recorded_at_placing() {
    let start = a5_b3();
    let placing = step(&start, start.placing(B, 4));
    assert_eq!(
        placing.placed(B, release(5, 5, 3), &[]),
        Err(Refusal::AnchorChanged)
    );
    assert_eq!(
        placing.placed(B, release(3, 5, 3), &[]),
        Err(Refusal::AnchorChanged)
    );
    assert!(placing.placed(B, release(4, 5, 3), &[]).is_ok());
}

#[test]
fn placed_refuses_what_admission_refuses() {
    let start = a5_b3();
    let placing = step(&start, start.placing(B, 5));
    let placed = |admitted, pending: &[&[u8]]| placing.placed(B, admitted, pending);
    // Not in `placing`.
    assert_eq!(
        start.placed(B, release(5, 5, 3), &[]),
        Err(Refusal::SlotState)
    );
    assert_eq!(
        placing.placed(A, release(5, 5, 3), &[]),
        Err(Refusal::SlotState)
    );
    // A sequence at or below good_sequence (2).
    assert_eq!(placed(release(5, 5, 2), &[]), Err(Refusal::Rollback));
    assert_eq!(placed(release(5, 5, 1), &[]), Err(Refusal::Rollback));
    // Admitted under a root nothing reaches; reached once the rotation comes.
    assert_eq!(placed(release(5, 6, 3), &[]), Err(Refusal::RootNotReached));
    assert!(placed(release(5, 6, 3), &rots(5, 6)).is_ok());
    // Rotations that skip a version, repeat one, or are not rotations.
    assert_eq!(
        placed(release(5, 7, 3), &[rot(7)]),
        Err(Refusal::RootNotReached)
    );
    assert_eq!(
        placed(release(5, 5, 3), &[rot(5)]),
        Err(Refusal::RootNotReached)
    );
    assert_eq!(
        placed(release(5, 5, 3), &[root_object(6)]),
        Err(Refusal::Malformed)
    );
}

#[test]
fn placed_refuses_an_anchor_above_the_root_it_was_admitted_under() {
    let first = Record::first(root_object(1), A, 1, hash(1), 1).expect("first");
    let placing = step(&first, first.placing(B, 3));
    assert_eq!(
        placing.placed(B, release(3, 2, 2), &rots(1, 3)),
        Err(Refusal::RootNotReached)
    );
    assert!(placing.placed(B, release(3, 3, 2), &rots(1, 3)).is_ok());
}

#[test]
fn a_rotation_without_a_release_is_refused() {
    // Both slots good, A running. A rotation arrives with no release.
    let start = a5_b3();
    for rotations in [rots(5, 6), rots(5, 8), Vec::new(), vec![rot(9)]] {
        assert_eq!(
            start.stage_rotations(&rotations),
            Err(Refusal::RotationWithoutRelease)
        );
    }
    // The same with an update in flight, and on a fresh install.
    let placing = step(&start, start.placing(B, 5));
    assert_eq!(
        placing.stage_rotations(&rots(5, 6)),
        Err(Refusal::RotationWithoutRelease)
    );
    let first = Record::first(root_object(1), A, 1, hash(1), 1).expect("first");
    assert_eq!(
        first.stage_rotations(&rots(1, 2)),
        Err(Refusal::RotationWithoutRelease)
    );
    // The only way a rotation gets into a record: with its release.
    let placed = step(&placing, placing.placed(B, release(5, 6, 3), &rots(5, 6)));
    assert_eq!(placed.pending().collect::<Vec<_>>(), rots(5, 6));
}

#[test]
fn a_manifest_hash_of_zeros_is_refused() {
    let zero = [0u8; 64];
    assert_eq!(
        Record::first(root_object(1), A, 1, zero, 1),
        Err(Refusal::ManifestHash)
    );
    let start = a5_b3();
    let placing = step(&start, start.placing(B, 5));
    let admitted = Admitted {
        manifest_sha512: zero,
        ..release(5, 5, 3)
    };
    assert_eq!(placing.placed(B, admitted, &[]), Err(Refusal::ManifestHash));
}

#[test]
fn trial_and_good_follow_in_order() {
    let start = a5_b3();
    let placing = step(&start, start.placing(B, 5));
    let placed = step(&placing, placing.placed(B, release(5, 5, 3), &[]));
    assert_eq!(placed.good(B, 1), Err(Refusal::SlotState));
    assert_eq!(placed.trial(A), Err(Refusal::SlotState));
    let trial = step(&placed, placed.trial(B));
    assert_eq!(trial.trial(B), Err(Refusal::SlotState));
    let good = step(&trial, trial.good(B, 1));
    assert_eq!(good.good(B, 1), Err(Refusal::SlotState));
    assert_eq!(state_of(&good, B), Some(LiveState::Good));
}

// ---------------------------------------------------------------- the floors

#[test]
fn the_floors_and_the_chain_move_at_good_and_not_before() {
    let first = Record::first(root_object(1), A, 5, hash(5), 1).expect("first");
    let placing = step(&first, first.placing(B, 1));
    let placed = step(&placing, placing.placed(B, release(1, 3, 9), &rots(1, 3)));
    let trial = step(&placed, placed.trial(B));
    for record in [&placing, &placed, &trial] {
        assert_eq!((record.good_sequence(), record.policy_epoch()), (5, 1));
        assert_eq!(record.chain().len(), 0);
    }
    assert_eq!(trial.pending().len(), 2);
    let good = step(&trial, trial.good(B, 3));
    assert_eq!((good.good_sequence(), good.policy_epoch()), (9, 3));
    assert_eq!(good.chain().collect::<Vec<_>>(), rots(1, 3));
    assert_eq!(good.pending().len(), 0);
    // The old slot is still good: the fallback.
    assert_eq!(state_of(&good, A), Some(LiveState::Good));
}

#[test]
fn good_refuses_an_epoch_below_the_floor_or_below_the_new_root() {
    let first = Record::first(root_object(1), A, 5, hash(5), 3).expect("first");
    let placing = step(&first, first.placing(B, 1));
    let placed = step(&placing, placing.placed(B, release(1, 1, 6), &[]));
    let trial = step(&placed, placed.trial(B));
    assert_eq!(trial.good(B, 2), Err(Refusal::PolicyEpoch));
    assert!(trial.good(B, 3).is_ok());

    // The pending rotations lead to a root whose own epoch is 2: a
    // manifest epoch of 1 cannot be what makes it good.
    let first = Record::first(root_object(EPOCH_2_FROM - 1), A, 5, hash(5), 1).expect("first");
    let placing = step(&first, first.placing(B, EPOCH_2_FROM - 1));
    let admitted = release(EPOCH_2_FROM - 1, EPOCH_2_FROM, 6);
    let pending = rots(EPOCH_2_FROM - 1, EPOCH_2_FROM);
    let placed = step(&placing, placing.placed(B, admitted, &pending));
    let trial = step(&placed, placed.trial(B));
    assert_eq!(trial.good(B, 1), Err(Refusal::PolicyEpoch));
    assert_eq!(step(&trial, trial.good(B, 2)).policy_epoch(), 2);
}

// ------------------------------------------------------------------ the cap

#[test]
fn cap_refuses_ninth_rotation_under_a_pinned_base() {
    // The device keeps running slot A (anchor 1) and every update goes to
    // slot B with one rotation. A's anchor holds the base at 1.
    let mut record = Record::first(root_object(1), A, 1, hash(1), 1).expect("first");
    for version in 2..=9 {
        let admitted = release(1, version, u64::from(version));
        record = update(&record, B, admitted, &rots(version - 1, version));
        assert_eq!(record.base_version(), 1);
    }
    assert_eq!(record.chain().len(), MAX_ROTATIONS);
    // The ninth: no single update carried more than one.
    let placing = step(&record, record.placing(B, 1));
    assert_eq!(
        placing.placed(B, release(1, 10, 10), &rots(9, 10)),
        Err(Refusal::TooManyRotations { holder: A })
    );
    // Without a rotation the update still goes in.
    assert!(placing.placed(B, release(1, 9, 10), &[]).is_ok());

    // The way out: boot B, and let the next update overwrite A. That
    // `placing` is where the base rises; then there is room again.
    let record = update(&record, B, release(9, 9, 10), &[]);
    assert_eq!((record.base_version(), record.base_holder()), (1, A));
    let placing = step(&record, record.placing(A, 9));
    assert_eq!((placing.base_version(), placing.chain().len()), (9, 0));
    assert!(placing.placed(A, release(9, 10, 11), &rots(9, 10)).is_ok());
}

#[test]
fn cap_refuses_one_update_with_nine_rotations() {
    let first = Record::first(root_object(1), A, 1, hash(1), 1).expect("first");
    let placing = step(&first, first.placing(B, 1));
    assert_eq!(
        placing.placed(B, release(1, 10, 2), &rots(1, 10)),
        Err(Refusal::TooManyRotations { holder: A })
    );
    let eight = step(&placing, placing.placed(B, release(1, 9, 2), &rots(1, 9)));
    assert_eq!(eight.encode().len(), MAX_LEN);
}

// ------------------------------------------------------------- step rules

#[test]
fn check_step_refuses_what_no_change_may_do() {
    let start = a5_b3();
    let next = step(&start, start.placing(B, 3));
    assert_eq!(check_step(&start, &start), Err(Refusal::Inconsistent));
    let after = step(&next, next.placed(B, release(3, 5, 3), &[]));
    assert_eq!(check_step(&start, &after), Err(Refusal::Inconsistent));

    // The floors and the base, read from records that are each valid.
    let low = Record::decode(&with(&start.encode(), 16, &[1])).expect("generation 1");
    let floor = |sequence: u64, epoch: u32| {
        let record = Record::first(root_object(3), B, sequence, hash(1), epoch).expect("first");
        Record::decode(&with(&record.encode(), 16, &[2])).expect("generation 2")
    };
    let old = Record::first(root_object(3), B, 4, hash(1), 2).expect("first");
    assert_eq!(check_step(&old, &floor(4, 2)), Ok(()));
    assert_eq!(check_step(&old, &floor(3, 2)), Err(Refusal::Inconsistent));
    assert_eq!(check_step(&old, &floor(4, 1)), Err(Refusal::Inconsistent));

    // A base that is neither the old one nor from the old chain: the
    // fixture's root 1 is another root than this chain's root 1... and a
    // base below the old one.
    let other = Record::first(root_object(1), B, 1, hash(1), 1).expect("first");
    let other = Record::decode(&with(&other.encode(), 16, &[2])).expect("generation 2");
    assert_eq!(check_step(&low, &other), Err(Refusal::Inconsistent));
    // A root above the chain: not reached by dropping history.
    let above = Record::first(root_object(7), B, 2, hash(1), 1).expect("first");
    let above = Record::decode(&with(&above.encode(), 16, &[2])).expect("generation 2");
    assert_eq!(check_step(&low, &above), Err(Refusal::Inconsistent));
}

#[test]
fn the_generation_cannot_wrap() {
    let start = a5_b3();
    let last = Record::decode(&with(&start.encode(), 16, &[0xFF; 8])).expect("the last");
    assert_eq!(last.generation(), u64::MAX);
    assert_eq!(last.placing(B, 5), Err(Refusal::Exhausted));
}

// ------------------------------------------------------------- two copies

#[test]
fn select_takes_the_newer_readable_copy_and_writes_the_other() {
    let one = Record::first(root_object(1), A, 1, hash(1), 1).expect("first");
    let two = step(&one, one.placing(B, 1));
    let (one_bytes, two_bytes) = (one.encode(), two.encode());
    let mut torn = two_bytes.clone();
    torn[300] ^= 1;

    let none = select(&[], &[]);
    assert_eq!((none.current, none.write_to), (None, CopyId::A));
    let none = select(&torn, &[0; MAX_LEN]);
    assert_eq!((none.current, none.write_to), (None, CopyId::A));

    let check = |a: &[u8], b: &[u8], copy: CopyId, record: &Record| {
        let selected = select(a, b);
        assert_eq!(selected.current, Some((copy, record.clone())));
        assert_eq!(selected.write_to, copy.other());
    };
    check(&one_bytes, &[], CopyId::A, &one);
    check(&[], &one_bytes, CopyId::B, &one);
    check(&one_bytes, &two_bytes, CopyId::B, &two);
    check(&two_bytes, &one_bytes, CopyId::A, &two);
    // The newer copy is torn: the older one is the record.
    check(&one_bytes, &torn, CopyId::A, &one);
    check(&torn, &one_bytes, CopyId::B, &one);
    // Equal generations: copy A.
    check(&one_bytes, &one_bytes, CopyId::A, &one);
}

// --------------------------------------------------------------- power cut

const BLOCK: usize = 512;

/// The store: two regions of `MAX_LEN` bytes, as the record's two copies.
struct Store {
    copies: [Vec<u8>; 2],
}

impl Store {
    fn new() -> Self {
        Self {
            copies: [vec![0; MAX_LEN], vec![0; MAX_LEN]],
        }
    }

    fn select(&self) -> signed_manifest_core::trust::Selected {
        select(&self.copies[0], &self.copies[1])
    }

    /// The store as it would be if the power went during the write of
    /// `image` to `copy`, with exactly the blocks `landed` picks written.
    fn cut(&self, copy: CopyId, image: &[u8], landed: impl Fn(usize) -> bool) -> Self {
        let mut after = Self {
            copies: self.copies.clone(),
        };
        let region = &mut after.copies[copy as usize];
        for (index, block) in image.chunks(BLOCK).enumerate() {
            if landed(index) {
                let start = index * BLOCK;
                region[start..start + block.len()].copy_from_slice(block);
            }
        }
        after
    }
}

/// A small fixed generator, so the random cuts are the same on every run.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
}

/// The blocks of an image in the groups the model enumerates in full.
///
/// A reader takes three things from a copy before the checksum has passed:
/// the magic and the format version, and the two rotation counts that give
/// the record's length. All are in block 0, with the rest of the header and
/// both slots (bytes 0 to 215). The checksum is the last 64 bytes. Every
/// other block is body (root objects), and reaches the reader only through
/// the checksum. So the groups are: block 0; each block that holds part of
/// the checksum; one body block taken alone; the rest of the body together.
fn block_groups(image_len: usize) -> Vec<Vec<usize>> {
    let blocks = image_len.div_ceil(BLOCK);
    let checksum: Vec<usize> = ((image_len - 64) / BLOCK..blocks).collect();
    let body: Vec<usize> = (1..blocks)
        .filter(|block| !checksum.contains(block))
        .collect();
    let alone = body[body.len() / 2];
    let rest: Vec<usize> = body
        .iter()
        .copied()
        .filter(|&block| block != alone)
        .collect();
    let mut groups = vec![vec![0]];
    groups.extend(checksum.iter().map(|&block| vec![block]));
    groups.push(vec![alone]);
    groups.push(rest);
    // Every block is in exactly one group.
    let mut all: Vec<usize> = groups.concat();
    all.sort_unstable();
    assert_eq!(all, (0..blocks).collect::<Vec<_>>());
    groups
}

/// Write `new` after `old`, cutting the power in each way the model has
/// (listed in the body), and check that what is read back is the old record
/// or the new one, never anything else. Then finish the write.
///
/// **What the model is.** A copy is a run of 512-byte blocks; a cut leaves
/// some subset of the new image's blocks written and the rest as they were;
/// a block is written whole or not at all. The image is `Record::encode`'s
/// bytes, so **no real writer's block order is exercised here**: that is an
/// obligation on the rung that writes the store.
///
/// **What it does not cover:** a block that is itself half written, a sync
/// that reports success without writing, an earlier write landing after a
/// later one, and anything outside the two regions.
fn write_with_cuts(store: &mut Store, old: Option<&Record>, new: &Record, rng: &mut Lcg) -> usize {
    let before = store.select();
    assert_eq!(before.current.as_ref().map(|(_, record)| record), old);
    let target = before.write_to;
    let image = new.encode();
    let blocks = image.len().div_ceil(BLOCK);
    let mut cuts = 0;

    let mut check = |after: Store| {
        // A block that did not land may hold the same bytes already (the
        // copy being overwritten is the record from two writes ago, and
        // the base is often unchanged). What counts is what is on the disk.
        let whole = after.copies[target as usize][..image.len()] == image[..];
        let selected = after.select();
        let read = selected.current.as_ref().map(|(_, record)| record);
        if whole {
            assert_eq!(read, Some(new), "a finished write is read back");
        } else {
            assert_eq!(read, old, "a cut write leaves the old record");
            // The torn copy is the one written next, so the old record is
            // never the target while it is the only readable one.
            assert_eq!(selected.write_to, target);
        }
        // Whatever was read is a record: its rules, the base rule's
        // invariant among them, held when it was decoded.
        if let Some(record) = read {
            record.check().expect("a record read back keeps its rules");
        }
        cuts += usize::from(!whole);
    };

    // In full: every subset of the block groups (see `block_groups`).
    let groups = block_groups(image.len());
    for subset in 0u32..1 << groups.len() {
        let landed: Vec<usize> = groups
            .iter()
            .enumerate()
            .filter(|(group, _)| subset & (1 << group) != 0)
            .flat_map(|(_, members)| members.iter().copied())
            .collect();
        check(store.cut(target, &image, |index| landed.contains(&index)));
    }
    // In full: every block but one, for each block. This is what shows a
    // single body block is not interchangeable with stale bytes.
    for missing in 0..blocks {
        check(store.cut(target, &image, |index| index != missing));
    }
    // In full: the first n blocks landed, in order, and the last n.
    for n in 0..=blocks {
        check(store.cut(target, &image, |index| index < n));
    }
    for n in 1..blocks {
        check(store.cut(target, &image, |index| index >= blocks - n));
    }
    // A sample, not an enumeration: 60 seeded random subsets of the blocks.
    for _ in 0..60 {
        let mask: Vec<bool> = (0..blocks).map(|_| rng.next().is_multiple_of(2)).collect();
        check(store.cut(target, &image, |index| mask[index]));
    }

    *store = store.cut(target, &image, |_| true);
    let after = store.select();
    assert_eq!(after.current, Some((target, new.clone())));
    cuts
}

/// The fourteen writes the cut tests use: a fresh install, three updates
/// that alternate slots and bring rotations, an abandoned update, and the
/// base rising twice.
fn history() -> Vec<Record> {
    let mut records = vec![Record::first(root_object(1), A, 1, hash(1), 1).expect("first")];
    fn push(records: &mut Vec<Record>, change: impl FnOnce(&Record) -> Result<Record, Refusal>) {
        let last = records.last().expect("a record");
        let next = step(last, change(last));
        records.push(next);
    }
    // Update 1, into B: anchor 2, with the rotations to 3.
    push(&mut records, |last| last.placing(B, 2));
    push(&mut records, |last| {
        last.placed(B, release(2, 3, 2), &rots(1, 3))
    });
    push(&mut records, |last| last.trial(B));
    push(&mut records, |last| last.good(B, 1));
    // Update 2, into A: anchor 3. The base rises to 2 (B's anchor).
    push(&mut records, |last| last.placing(A, 3));
    push(&mut records, |last| {
        last.placed(A, release(3, 4, 3), &rots(3, 4))
    });
    push(&mut records, |last| last.trial(A));
    push(&mut records, |last| last.good(A, 1));
    // An update into B that is abandoned after `placing`, then one that
    // is not. The base rises to 3 at the first of the two: B's old anchor
    // (2) is cleared there, and A's is 3.
    push(&mut records, |last| last.placing(B, 3));
    push(&mut records, |last| last.placing(B, 4));
    push(&mut records, |last| last.placed(B, release(4, 4, 4), &[]));
    push(&mut records, |last| last.trial(B));
    push(&mut records, |last| last.good(B, 1));
    let bases: Vec<u32> = records.iter().map(Record::base_version).collect();
    assert_eq!(bases, [1, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 3]);
    records
}

#[test]
fn a_power_cut_in_the_model_leaves_the_old_record_or_the_new_one() {
    let records = history();
    let mut store = Store::new();
    let mut rng = Lcg(0x4E45_4F54_5255_5354);
    let mut old: Option<&Record> = None;
    let mut cuts = 0;
    for new in &records {
        cuts += write_with_cuts(&mut store, old, new, &mut rng);
        old = Some(new);
    }
    // The model ran: a floor on the number of cuts, so an empty loop
    // cannot pass.
    assert!(cuts > 3_000, "only {cuts} cuts were tried");
}

#[test]
fn a_reader_takes_nothing_from_the_body_before_the_checksum() {
    // Why one body block can stand for all of them in `block_groups`: with
    // any one block of the body altered, and nothing else, the copy is
    // refused as torn. Every body block of every record in the history,
    // and of the largest record there can be.
    let first = Record::first(root_object(1), A, 1, hash(1), 1).expect("first");
    let placing = step(&first, first.placing(B, 1));
    let largest = step(&placing, placing.placed(B, release(1, 9, 2), &rots(1, 9)));
    assert_eq!(largest.encode().len(), MAX_LEN);
    let mut records = history();
    records.push(largest);
    let mut altered_blocks = 0;
    for record in &records {
        let image = record.encode();
        let body_end = (image.len() - 64) / BLOCK;
        for block in 1..body_end {
            let mut altered = image.clone();
            altered[block * BLOCK + 7] ^= 0x10;
            assert_eq!(
                Record::decode(&altered),
                Err(Refusal::Torn),
                "block {block}"
            );
            // The same block as a stale one: all zeros, all ones.
            for stale in [0x00, 0xFF] {
                let mut altered = image.clone();
                altered[block * BLOCK..(block + 1) * BLOCK].fill(stale);
                assert_eq!(
                    Record::decode(&altered),
                    Err(Refusal::Torn),
                    "block {block}"
                );
            }
            altered_blocks += 1;
        }
    }
    assert!(altered_blocks > 1_000, "only {altered_blocks} blocks");
}

#[test]
fn the_power_cut_model_can_see_a_mixed_copy() {
    // Control for the model above: if a copy that mixes two records were
    // readable, `select` would return it. Splice the first half of one
    // record onto the second half of another of the same length and
    // reseal it: it reads, as neither. So the checksum is what the model
    // relies on, and the model would notice a reader that skipped it.
    let one = Record::first(root_object(1), A, 1, hash(1), 1).expect("first");
    let two = step(&one, one.placing(B, 1));
    let (a, b) = (one.encode(), two.encode());
    assert_eq!(a.len(), b.len());
    let mut mixed = b[..HEADER_LEN].to_vec();
    mixed.extend_from_slice(&a[HEADER_LEN..]);
    assert_eq!(Record::decode(&mixed), Err(Refusal::Torn));
    let read = Record::decode(&reseal(mixed)).expect("a resealed mix reads");
    assert_ne!(read, one);
    assert_ne!(read, two);
}
