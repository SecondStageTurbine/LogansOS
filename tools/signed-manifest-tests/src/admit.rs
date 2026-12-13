// SPDX-License-Identifier: MPL-2.0
//! The admission decision (OT-129 rung 2b.2): `admit`, `boot_root` and
//! `verify_bootable`. One refusal test per gate of the research's list
//! (wrong key, epoch, platform, replay, root rotation, revocation,
//! recovery), the two-signature rule, and the run-time kill-switch. The
//! rules are 4.3 and 4.6 of
//! `docs/THINK-2026-12-06-ot129-2b-signed-admission.md`.

use signed_manifest_core::Error;
use signed_manifest_core::admit::{
    Admission, AnchorRefusal, Host, Off, Refused, Update, admit, boot_root, manifest_sha512,
};
use signed_manifest_core::envelope::{HEADER_LEN, Role};
use signed_manifest_core::release::{ReleaseManifest, label};
use signed_manifest_core::sign::sign;
use signed_manifest_core::trust::{
    BASE_OFFSET, LiveState, ROOT_OBJECT_LEN, ROTATION_LEN, Record, Refusal, Slot, SlotId,
};
use signed_manifest_core::verify::{Boot, verify_bootable};

use crate::oracle;
use crate::tests::{
    NOW, PLATFORM, PRODUCT, big, manifest, release_1, release_2, root_a, signed_release, slots, st,
};
use crate::trust::{key_1, key_2_release, metadata, reseal, root_object, rot, rots, step};

use SlotId::{A, B};

// ---------------------------------------------------------------- fixtures

/// A release under key version 1, signed by release pair 1.
fn rel(sequence: u64, applies_over: u64, kernel_root: u32, epoch: u32) -> Vec<u8> {
    signed_release(
        &rel_value(sequence, applies_over, kernel_root, epoch),
        &release_1(),
    )
}

fn rel_value(sequence: u64, applies_over: u64, kernel_root: u32, epoch: u32) -> ReleaseManifest {
    ReleaseManifest {
        sequence,
        min_installed_sequence: applies_over,
        kernel_root_version: kernel_root,
        policy_epoch: epoch,
        ..manifest()
    }
}

/// The release installed first: sequence 5, kernel built against root 3.
fn installed() -> Vec<u8> {
    rel(5, 0, 3, 1)
}

/// Slot B good with `installed()`, on root 3.
fn fresh() -> Record {
    Record::first(root_object(3), B, 5, manifest_sha512(&installed()), 1).expect("first")
}

fn host<'a>(anchor: &'a [u8], record: &'a Record) -> Host<'a> {
    Host {
        anchor,
        record: Some(record),
        admission_enabled: true,
        product: &PRODUCT,
        platform: &PLATFORM,
        now: NOW,
    }
}

fn update<'a>(manifest: &'a [u8], rotations: &'a [&'a [u8]], slot: SlotId) -> Update<'a> {
    Update {
        manifest,
        rotations,
        slot,
    }
}

/// Admit into A on the fresh device, running the kernel built against 3.
fn try_fresh(manifest: &[u8], rotations: &[&[u8]]) -> Result<Admission, Refused> {
    let record = fresh();
    admit(
        &host(root_object(3), &record),
        &update(manifest, rotations, A),
        st(),
    )
}

fn refused(result: Result<Admission, Refused>) -> Refused {
    result.expect_err("the update is refused")
}

/// Write an admission's two records, then trial and good.
fn carry(record: &Record, admission: &Admission, slot: SlotId, epoch: u32) -> Record {
    let placing = step(record, Ok(admission.placing.clone()));
    let placed = step(&placing, Ok(admission.placed.clone()));
    let trial = step(&placed, placed.trial(slot));
    step(&trial, trial.good(slot, epoch))
}

fn state(record: &Record, slot: SlotId) -> Option<LiveState> {
    match record.slot(slot) {
        Slot::Live { state, .. } => Some(*state),
        _ => None,
    }
}

// ------------------------------------------------------------- admitting

#[test]
fn a_plain_update_is_admitted_with_the_two_records_to_write() {
    big(|| {
        let record = fresh();
        let object = rel(7, 3, 3, 1);
        let admission = admit(
            &host(root_object(3), &record),
            &update(&object, &[], A),
            st(),
        )
        .expect("admitted");
        assert_eq!(admission.admitted.sequence, 7);
        assert_eq!(admission.admitted.anchor_version, 3);
        assert_eq!(admission.admitted.root_version, 3);
        assert_eq!(admission.admitted.manifest_sha512, manifest_sha512(&object));
        assert_eq!(admission.root.metadata().root_version, 3);
        // The records are exactly what the record's own changes give.
        let placing = record.placing(A, 3).expect("placing");
        assert_eq!(admission.placing, placing);
        assert_eq!(
            admission.placed,
            placing.placed(A, admission.admitted, &[]).expect("placed")
        );
        assert_eq!(state(&admission.placed, A), Some(LiveState::Placed));
        // Nothing moved yet: the floors move at good.
        assert_eq!(admission.placed.good_sequence(), 5);
        let good = carry(&record, &admission, A, 1);
        assert_eq!(good.good_sequence(), 7);
        // The artifacts are checked through the admitted release.
        admission
            .release
            .check_artifact(
                signed_manifest_core::release::ArtifactKind::Kernel,
                b"kernel",
                oracle::KERNEL,
            )
            .expect("the kernel is the manifest's");
    });
}

#[test]
fn an_update_with_rotations_is_verified_under_the_root_they_reach() {
    big(|| {
        let record = fresh();
        let rotations = rots(3, 5);
        // The kernel built against the new root.
        let admission = admit(
            &host(root_object(3), &record),
            &update(&rel(7, 0, 5, 1), &rotations, A),
            st(),
        )
        .expect("admitted");
        assert_eq!(admission.admitted.root_version, 5);
        assert_eq!(admission.admitted.anchor_version, 5);
        assert_eq!(admission.placed.pending().len(), 2);
        assert_eq!(admission.placed.chain().len(), 0, "pending until good");
        let good = carry(&record, &admission, A, 1);
        assert_eq!((good.chain().len(), good.pending().len()), (2, 0));

        // A kernel built against the older root, under the newer one.
        let admission = admit(
            &host(root_object(3), &record),
            &update(&rel(7, 0, 3, 1), &rotations, A),
            st(),
        )
        .expect("admitted");
        assert_eq!(
            (
                admission.admitted.anchor_version,
                admission.admitted.root_version
            ),
            (3, 5)
        );
    });
}

#[test]
fn the_first_release_under_a_new_release_key_is_admitted_from_sequence_one() {
    big(|| {
        let record = key_1();
        let anchor = oracle::root_v1_object();
        let rotation = oracle::root_v2_rotation();
        let object = key_2_release(1, 0);
        let admission = admit(
            &host(&anchor, &record),
            &update(&object, &[&rotation], B),
            st(),
        )
        .expect("admitted");
        assert_eq!(admission.admitted.sequence, 1);
        assert!(record.good_sequence() > 1, "the old floor is far above");
        let good = carry(&record, &admission, B, 2);
        assert_eq!((good.good_sequence(), good.release_key_version()), (1, 2));

        // The same release naming a release it must be applied over.
        assert_eq!(
            refused(admit(
                &host(&anchor, &record),
                &update(&key_2_release(2, 1), &[&rotation], B),
                st(),
            )),
            Refused::Object(Error::TooOldToUpgrade)
        );
        // Without its rotation it is under a key the device does not trust.
        assert_eq!(
            refused(admit(
                &host(&anchor, &record),
                &update(&object, &[], B),
                st()
            )),
            Refused::Object(Error::UntrustedReleaseKey)
        );
    });
}

// ----------------------------------------------------- the kill-switch

/// "Admission off" refuses a valid update and checks nothing further. It is
/// the only thing the switch does: there is no input to `admit`,
/// `boot_root` or `verify_bootable` that skips a check.
#[test]
fn admission_off_refuses_a_valid_update_and_never_weakens_a_check() {
    big(|| {
        let record = fresh();
        let object = rel(7, 3, 3, 1);
        let on = host(root_object(3), &record);
        admit(&on, &update(&object, &[], A), st()).expect("admitted when on");
        let off = Host {
            admission_enabled: false,
            ..on
        };
        assert_eq!(
            refused(admit(&off, &update(&object, &[], A), st())),
            Refused::Off(Off::Disabled)
        );
        // Off is off for a bad update too: it is not reported as verified
        // or as failing a check that did not run.
        assert_eq!(
            refused(admit(&off, &update(b"not an object", &[], A), st())),
            Refused::Off(Off::Disabled)
        );
        // No record: off, and the reason says so.
        let none = Host { record: None, ..on };
        assert_eq!(
            refused(admit(&none, &update(&object, &[], A), st())),
            Refused::Off(Off::NoRecord)
        );
    });
}

// ----------------------------------------------- one refusal per gate

#[test]
fn both_signatures_are_needed() {
    big(|| {
        let object = rel(7, 3, 3, 1);
        let body_len = object.len() - HEADER_LEN - (4 + 32 + 64) - (4 + 32 + 4627);
        let (ed25519, mldsa87) = slots(body_len);
        for slot in [ed25519, mldsa87] {
            let mut bad = object.clone();
            bad[slot.end - 1] ^= 1;
            assert_eq!(
                refused(try_fresh(&bad, &[])),
                Refused::Object(Error::BadSignature)
            );
        }
        assert!(try_fresh(&object, &[]).is_ok());
    });
}

#[test]
fn wrong_key() {
    big(|| {
        // Signed by another pair, claiming the trusted pair's identifier.
        let forged = signed_release(&rel_value(7, 3, 3, 1), &release_2());
        assert_eq!(
            refused(try_fresh(&forged, &[])),
            Refused::Object(Error::BadSignature)
        );
        // Signed by another pair and saying so.
        let mut other = rel_value(7, 3, 3, 1);
        other.release_pair_id = release_2().public().pair_id();
        assert_eq!(
            refused(try_fresh(&signed_release(&other, &release_2()), &[])),
            Refused::Object(Error::UntrustedReleaseKey)
        );
        // A root object where a release is expected.
        assert_eq!(
            refused(try_fresh(root_object(3), &[])),
            Refused::Object(Error::WrongRole)
        );
    });
}

#[test]
fn wrong_epoch_platform_or_product() {
    big(|| {
        assert_eq!(
            refused(try_fresh(&rel(7, 3, 3, 2), &[])),
            Refused::Object(Error::PolicyEpoch)
        );
        let mut value = rel_value(7, 3, 3, 1);
        value.platform = label("aarch64-uefi").unwrap();
        assert_eq!(
            refused(try_fresh(&signed_release(&value, &release_1()), &[])),
            Refused::Object(Error::WrongDevice)
        );
        let mut value = rel_value(7, 3, 3, 1);
        value.product = label("otheros").unwrap();
        assert_eq!(
            refused(try_fresh(&signed_release(&value, &release_1()), &[])),
            Refused::Object(Error::WrongDevice)
        );
    });
}

#[test]
fn replay_and_the_upgrade_path() {
    big(|| {
        // The installed sequence again, and one below it.
        for sequence in [5, 4, 1] {
            assert_eq!(
                refused(try_fresh(&rel(sequence, 0, 3, 1), &[])),
                Refused::Object(Error::Rollback)
            );
        }
        assert!(try_fresh(&rel(6, 0, 3, 1), &[]).is_ok());
        // Applies only over sequence 6 or later; the device has 5.
        assert_eq!(
            refused(try_fresh(&rel(7, 6, 3, 1), &[])),
            Refused::Object(Error::TooOldToUpgrade)
        );
    });
}

#[test]
fn expiry_is_checked_only_when_the_time_is_known() {
    big(|| {
        let record = fresh();
        let object = rel(7, 3, 3, 1);
        let on = host(root_object(3), &record);
        let late = Host {
            now: Some(1_950_000_000),
            ..on
        };
        assert_eq!(
            refused(admit(&late, &update(&object, &[], A), st())),
            Refused::Object(Error::Expired)
        );
        let unknown = Host { now: None, ..on };
        assert!(admit(&unknown, &update(&object, &[], A), st()).is_ok());
    });
}

#[test]
fn root_rotation() {
    big(|| {
        // A rotation that skips a version.
        assert_eq!(
            refused(try_fresh(&rel(7, 3, 3, 1), &[rot(5)])),
            Refused::Object(Error::RootChain)
        );
        // One whose second signature is damaged.
        let mut bad = rot(4).to_vec();
        *bad.last_mut().unwrap() ^= 1;
        assert_eq!(
            refused(try_fresh(&rel(7, 3, 3, 1), &[&bad])),
            Refused::Object(Error::BadSignature)
        );
        // In the wrong order.
        assert_eq!(
            refused(try_fresh(&rel(7, 3, 3, 1), &[rot(5), rot(4)])),
            Refused::Object(Error::RootChain)
        );
        // A kernel built against a root the update does not reach.
        assert_eq!(
            refused(try_fresh(&rel(7, 3, 6, 1), &rots(3, 5))),
            Refused::Object(Error::KernelRoot)
        );
        // Nine in one update.
        assert_eq!(
            refused(try_fresh(&rel(7, 3, 3, 1), &rots(3, 12))),
            Refused::Record(Refusal::TooManyRotations { holder: B })
        );
    });
}

#[test]
fn the_cap_binds_when_rotations_pile_up_under_a_pinned_base() {
    big(|| {
        // B stays on root 3; A is taken to root 9: six rotations on the chain.
        let record = fresh();
        let rotations = rots(3, 9);
        let first = admit(
            &host(root_object(3), &record),
            &update(&rel(7, 0, 9, 1), &rotations, A),
            st(),
        )
        .expect("admitted");
        let record = carry(&record, &first, A, 1);
        assert_eq!((record.base_version(), record.chain().len()), (3, 6));
        // Running B's kernel, replacing A with three more: nine above the base.
        let more = rots(9, 12);
        assert_eq!(
            refused(admit(
                &host(root_object(3), &record),
                &update(&rel(8, 0, 12, 2), &more, A),
                st(),
            )),
            Refused::Record(Refusal::TooManyRotations { holder: B })
        );
        // Two more fit.
        let two = rots(9, 11);
        assert!(
            admit(
                &host(root_object(3), &record),
                &update(&rel(8, 0, 11, 2), &two, A),
                st(),
            )
            .is_ok()
        );
    });
}

#[test]
fn revocation_is_by_epoch() {
    big(|| {
        // Take A to root 11, which carries policy epoch 2.
        let record = fresh();
        let rotations = rots(3, 11);
        let first = admit(
            &host(root_object(3), &record),
            &update(&rel(7, 0, 11, 2), &rotations, A),
            st(),
        )
        .expect("admitted");
        let record = carry(&record, &first, A, 2);
        assert_eq!(record.policy_epoch(), 2);
        // A release of the old epoch, with a higher sequence, is shut out.
        let running = host(root_object(11), &record);
        assert_eq!(
            refused(admit(&running, &update(&rel(9, 0, 3, 1), &[], B), st())),
            Refused::Object(Error::PolicyEpoch)
        );
        assert!(admit(&running, &update(&rel(9, 0, 11, 2), &[], B), st()).is_ok());
    });
}

#[test]
fn the_record_refuses_what_it_must() {
    big(|| {
        // A kernel built against a root below the base.
        let on_5 =
            Record::first(root_object(5), B, 5, manifest_sha512(&installed()), 1).expect("first");
        assert_eq!(
            refused(admit(
                &host(root_object(5), &on_5),
                &update(&rel(7, 3, 3, 1), &[], A),
                st(),
            )),
            Refused::Record(Refusal::AnchorBelowBase)
        );
        // Placing over the only good slot's partner while it is not good:
        // A is placed, and an update for B would leave no good slot.
        let record = fresh();
        let object = rel(7, 3, 3, 1);
        let first = admit(
            &host(root_object(3), &record),
            &update(&object, &[], A),
            st(),
        )
        .expect("admitted");
        assert_eq!(
            refused(admit(
                &host(root_object(3), &first.placed),
                &update(&rel(8, 3, 3, 1), &[], B),
                st(),
            )),
            Refused::Record(Refusal::NoGoodSlot)
        );
    });
}

// ------------------------------------------- the anchor and the record

/// A root at version 3 that is validly signed and is not the chain's.
fn fork_of_3() -> Vec<u8> {
    let mut other = metadata(3);
    other.policy_epoch = 9;
    sign(
        Role::Root,
        &other.encode(),
        &root_a(),
        pq_core::mldsa87::Hedge::Deterministic,
        st(),
    )
    .expect("sign")
}

/// `fresh()` taken to root 5 in A, with the rotation to 5 damaged on the
/// record (the checksum recomputed, so only the signature is wrong).
fn damaged_chain() -> Record {
    let record = fresh();
    let rotations = rots(3, 5);
    let first = admit(
        &host(root_object(3), &record),
        &update(&rel(7, 0, 5, 1), &rotations, A),
        st(),
    )
    .expect("admitted");
    let good = carry(&record, &first, A, 1);
    let mut bytes = good.encode();
    let end_of_rotation_5 = BASE_OFFSET + ROOT_OBJECT_LEN + 2 * ROTATION_LEN;
    bytes[end_of_rotation_5 - 1] ^= 1;
    Record::decode(&reseal(bytes)).expect("the record's layout rules still hold")
}

#[test]
fn the_running_kernels_anchor_must_be_on_the_committed_chain() {
    big(|| {
        let object = rel(7, 3, 5, 1);
        let on_5 =
            Record::first(root_object(5), B, 5, manifest_sha512(&installed()), 1).expect("first");
        let try_with = |anchor: &[u8], record: &Record| {
            refused(admit(&host(anchor, record), &update(&object, &[], A), st()))
        };
        assert_eq!(
            try_with(root_object(3), &on_5),
            Refused::Anchor(AnchorRefusal::BelowBase)
        );
        assert_eq!(
            try_with(root_object(9), &on_5),
            Refused::Anchor(AnchorRefusal::NotReached)
        );
        assert_eq!(
            try_with(&fork_of_3(), &fresh()),
            Refused::Anchor(AnchorRefusal::Fork)
        );
        // An anchor that does not verify under its own pair.
        let mut bad = root_object(3).to_vec();
        *bad.last_mut().unwrap() ^= 1;
        assert_eq!(
            try_with(&bad, &fresh()),
            Refused::Object(Error::BadSignature)
        );
        // Running a release that is placed, not yet good: its kernel's
        // anchor is reached only by the pending rotations.
        let record = fresh();
        let rotations = rots(3, 5);
        let first = admit(
            &host(root_object(3), &record),
            &update(&rel(7, 0, 5, 1), &rotations, A),
            st(),
        )
        .expect("admitted");
        assert_eq!(
            try_with(root_object(5), &first.placed),
            Refused::Off(Off::RunningOnTrial)
        );
    });
}

#[test]
fn a_damaged_chain_turns_admission_off_and_trusts_the_proven_prefix() {
    big(|| {
        let record = damaged_chain();
        assert_eq!(record.chain().len(), 2);
        // B's kernel (anchor 3): rotation 4 verifies, rotation 5 does not.
        assert_eq!(
            refused(admit(
                &host(root_object(3), &record),
                &update(&rel(8, 0, 3, 1), &[], A),
                st(),
            )),
            Refused::Off(Off::ChainDamaged)
        );
        let boot = boot_root(root_object(3), Some(&record), B, st()).expect("a root");
        assert_eq!(boot.root.metadata().root_version, 4, "exactly the prefix");
        assert_eq!(boot.admission_off, Some(Off::ChainDamaged));
        assert_eq!(boot.policy_epoch_floor, Some(1), "the floors are kept");
        // A's kernel (anchor 5) is the record's root at 5, byte for byte:
        // the damage is in the second signature, after the root object.
        let boot = boot_root(root_object(5), Some(&record), A, st()).expect("a root");
        assert_eq!(boot.root.metadata().root_version, 5);
        assert_eq!(boot.admission_off, None);
    });
}

#[test]
fn boot_root_follows_the_slots_state() {
    big(|| {
        let record = fresh();
        let rotations = rots(3, 5);
        let object = rel(7, 0, 5, 1);
        let first = admit(
            &host(root_object(3), &record),
            &update(&object, &rotations, A),
            st(),
        )
        .expect("admitted");

        // No record: the anchor, floors unknown, admission off.
        let boot = boot_root(root_object(3), None, B, st()).expect("the anchor");
        assert_eq!(boot.root.metadata().root_version, 3);
        assert_eq!(
            (
                boot.policy_epoch_floor,
                boot.manifest_sha512,
                boot.admission_off
            ),
            (None, None, Some(Off::NoRecord))
        );

        // Empty and placing slots are never bootable.
        for (record, slot) in [(&record, A), (&first.placing, A)] {
            assert_eq!(
                boot_root(root_object(3), Some(record), slot, st()),
                Err(Refused::Record(Refusal::SlotState))
            );
        }

        // A placed slot: the pending rotations count, for that slot only.
        let placed = &first.placed;
        let boot = boot_root(root_object(5), Some(placed), A, st()).expect("placed");
        assert_eq!(boot.root.metadata().root_version, 5);
        assert_eq!(boot.manifest_sha512, Some(manifest_sha512(&object)));
        assert_eq!(boot.admission_off, None);
        let boot = boot_root(root_object(3), Some(placed), B, st()).expect("good");
        assert_eq!(boot.root.metadata().root_version, 3, "the chain only");
        assert_eq!(boot.manifest_sha512, Some(manifest_sha512(&installed())));
        // A good slot whose kernel claims a root only the pending reach.
        assert_eq!(
            boot_root(root_object(5), Some(placed), B, st()),
            Err(Refused::Anchor(AnchorRefusal::NotReached))
        );

        // Below the base, beyond the record, and a fork.
        let on_5 =
            Record::first(root_object(5), B, 5, manifest_sha512(&installed()), 1).expect("first");
        assert_eq!(
            boot_root(root_object(3), Some(&on_5), B, st()),
            Err(Refused::Anchor(AnchorRefusal::BelowBase))
        );
        assert_eq!(
            boot_root(root_object(9), Some(&on_5), B, st()),
            Err(Refused::Anchor(AnchorRefusal::NotReached))
        );
        assert_eq!(
            boot_root(&fork_of_3(), Some(&record), B, st()),
            Err(Refused::Anchor(AnchorRefusal::Fork))
        );
    });
}

// ------------------------------------------------------- the boot check

/// A updated to sequence 7 and good; B still holds sequence 5.
fn two_good() -> (Record, Vec<u8>) {
    let record = fresh();
    let object = rel(7, 3, 3, 1);
    let admission = admit(
        &host(root_object(3), &record),
        &update(&object, &[], A),
        st(),
    )
    .expect("admitted");
    (carry(&record, &admission, A, 1), object)
}

fn boot_check(record: &Record, slot: SlotId, object: &[u8]) -> Result<(), Error> {
    let boot = boot_root(root_object(3), Some(record), slot, st()).expect("a root");
    verify_bootable(
        &boot.root,
        object,
        &Boot {
            product: &PRODUCT,
            platform: &PLATFORM,
            policy_epoch_floor: boot.policy_epoch_floor.unwrap(),
            manifest_sha512: &boot.manifest_sha512.unwrap(),
            anchor_version: 3,
        },
        st(),
    )
    .map(|_| ())
}

#[test]
fn an_older_or_aged_slot_still_boots() {
    big(|| {
        let (record, newer) = two_good();
        assert_eq!(record.good_sequence(), 7);
        // Sequence 5 is below the floor: admission refuses it, boot does not.
        assert_eq!(boot_check(&record, B, &installed()), Ok(()));
        assert_eq!(boot_check(&record, A, &newer), Ok(()));
        assert_eq!(
            refused(admit(
                &host(root_object(3), &record),
                &update(&installed(), &[], B),
                st(),
            )),
            Refused::Object(Error::Rollback)
        );
        // The fixture's expiry is 1,900,000,000. The boot check has no clock.
        let _: fn(
            &signed_manifest_core::verify::TrustedRoot,
            &[u8],
            &Boot<'_>,
            signed_manifest_core::StackBounds,
        ) -> Result<signed_manifest_core::verify::BootableRelease, Error> = verify_bootable;
    });
}

#[test]
fn manifest_hash_mismatch_refused() {
    big(|| {
        let (record, newer) = two_good();
        // A validly signed older manifest with the same kernel root, put
        // in B's place: every other boot check would pass.
        let older = rel(4, 0, 3, 1);
        assert_eq!(
            boot_check(&record, B, &older),
            Err(Error::NotTheAdmittedManifest)
        );
        // The other slot's manifest.
        assert_eq!(
            boot_check(&record, B, &newer),
            Err(Error::NotTheAdmittedManifest)
        );
        // Checked before anything else: bytes that are no object at all.
        assert_eq!(
            boot_check(&record, B, b"junk"),
            Err(Error::NotTheAdmittedManifest)
        );
    });
}

/// The boot check on `object` with the record's hash set to the object's
/// own, so the rule after the hash is what answers.
fn boot_check_past_the_hash(object: &[u8], floor: u32, anchor_version: u32) -> Result<(), Error> {
    let root = boot_root(root_object(3), None, B, st())
        .expect("root 3")
        .root;
    verify_bootable(
        &root,
        object,
        &Boot {
            product: &PRODUCT,
            platform: &PLATFORM,
            policy_epoch_floor: floor,
            manifest_sha512: &manifest_sha512(object),
            anchor_version,
        },
        st(),
    )
    .map(|_| ())
}

#[test]
fn kernel_root_not_the_compiled_anchor_refused() {
    big(|| {
        let object = installed();
        assert_eq!(boot_check_past_the_hash(&object, 1, 3), Ok(()));
        for other in [2, 4] {
            assert_eq!(
                boot_check_past_the_hash(&object, 1, other),
                Err(Error::NotThisKernel)
            );
        }
    });
}

#[test]
fn the_boot_check_keeps_every_other_gate() {
    big(|| {
        let object = installed();
        // Both signatures.
        let body_len = object.len() - HEADER_LEN - (4 + 32 + 64) - (4 + 32 + 4627);
        let (ed25519, mldsa87) = slots(body_len);
        for slot in [ed25519, mldsa87] {
            let mut bad = object.clone();
            bad[slot.end - 1] ^= 1;
            assert_eq!(
                boot_check_past_the_hash(&bad, 1, 3),
                Err(Error::BadSignature)
            );
        }
        // The key.
        let mut other = rel_value(5, 0, 3, 1);
        other.release_pair_id = release_2().public().pair_id();
        assert_eq!(
            boot_check_past_the_hash(&signed_release(&other, &release_2()), 1, 3),
            Err(Error::UntrustedReleaseKey)
        );
        // The epoch: the root's is below the floor; the manifest's is not
        // the root's.
        assert_eq!(
            boot_check_past_the_hash(&object, 2, 3),
            Err(Error::PolicyEpoch)
        );
        assert_eq!(
            boot_check_past_the_hash(&rel(5, 0, 3, 2), 1, 3),
            Err(Error::PolicyEpoch)
        );
        // The device.
        let mut value = rel_value(5, 0, 3, 1);
        value.platform = label("aarch64-uefi").unwrap();
        assert_eq!(
            boot_check_past_the_hash(&signed_release(&value, &release_1()), 1, 3),
            Err(Error::WrongDevice)
        );
        // The role.
        assert_eq!(
            boot_check_past_the_hash(root_object(3), 1, 3),
            Err(Error::WrongRole)
        );
    });
}
