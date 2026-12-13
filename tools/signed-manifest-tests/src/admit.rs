// SPDX-License-Identifier: MPL-2.0
//! The admission decision (OT-129 rung 2b.2): `admit`, `boot_root` and
//! `verify_bootable`. One refusal test per gate of the research's list
//! (wrong key, epoch, platform, replay, root rotation, revocation,
//! recovery), the two-signature rule, and the run-time kill-switch. The
//! rules are 4.3 and 4.6 of
//! `docs/THINK-2026-12-06-ot129-2b-signed-admission.md`.

use signed_manifest_core::Error;
use signed_manifest_core::StackBounds;
use signed_manifest_core::admit::{
    Admission, AnchorRefusal, Host, Off, Refused, Running, Update, admit, boot_root, follow,
    manifest_sha512,
};
use signed_manifest_core::envelope::{HEADER_LEN, Role};
use signed_manifest_core::release::{ReleaseManifest, label};
use signed_manifest_core::sign::sign;
use signed_manifest_core::trust::{
    BASE_OFFSET, LiveState, ROOT_OBJECT_LEN, ROTATION_LEN, Record, Refusal, Slot, SlotId,
};
use signed_manifest_core::verify::{Boot, BootableRelease, TrustedRoot, verify_bootable};

use crate::oracle;
use crate::tests::{
    NOW, PLATFORM, PRODUCT, big, manifest, release_1, release_2, root_a, signed_release, slots, st,
};
use crate::trust::{key_2_release, metadata, reseal, root_object, rot, rots, step};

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

/// The release installed first: sequence 5, kernel built against `root`.
fn installed_on(root: u32) -> Vec<u8> {
    rel(5, 0, root, 1)
}

fn installed() -> Vec<u8> {
    installed_on(3)
}

/// Slot B good with `installed_on(root)`, on that root.
fn first_on(root: u32) -> Record {
    Record::first(
        root_object(root),
        B,
        5,
        manifest_sha512(&installed_on(root)),
        1,
    )
    .expect("first")
}

fn fresh() -> Record {
    first_on(3)
}

/// The boot check for `slot`, as a kernel built against `anchor` runs it.
fn boot(
    anchor: &[u8],
    record: &Record,
    slot: SlotId,
    object: &[u8],
) -> (
    signed_manifest_core::admit::BootRoot,
    Result<BootableRelease, Error>,
) {
    let root = boot_root(anchor, Some(record), slot, st()).expect("a root");
    let anchor_version = TrustedRoot::anchor(anchor, st())
        .expect("the anchor")
        .metadata()
        .root_version;
    let release = verify_bootable(
        root.root(),
        object,
        &Boot {
            product: &PRODUCT,
            platform: &PLATFORM,
            policy_epoch_floor: root.policy_epoch_floor().unwrap(),
            manifest_sha512: root.manifest_sha512().unwrap(),
            anchor_version,
        },
        st(),
    );
    (root, release)
}

/// Boot `slot` and take the running value the boot check gives.
fn booted(anchor: &[u8], record: &Record, slot: SlotId, object: &[u8]) -> Running {
    let (root, release) = boot(anchor, record, slot, object);
    root.running(&release.expect("the slot boots"))
        .expect("a running slot")
}

/// The fresh device, booted from B.
fn running_b() -> Running {
    booted(root_object(3), &fresh(), B, &installed())
}

fn host<'a>(anchor: &'a [u8], record: &'a Record, running: &'a Running) -> Host<'a> {
    Host {
        anchor,
        record: Some(record),
        running,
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

/// Admit into A on the fresh device, running B's kernel (anchor 3).
fn try_fresh(manifest: &[u8], rotations: &[&[u8]]) -> Result<Admission, Refused> {
    let record = fresh();
    admit(
        &host(root_object(3), &record, &running_b()),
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

/// An update that must be admitted: admit it, and take its two records
/// through `check_step` to `good`. Every admitted case goes through here,
/// except relay 909's sequence, which takes its records to `good` by hand
/// because it stops at `trial` on the way.
fn admitted(host: &Host<'_>, update: &Update<'_>, epoch: u32) -> (Admission, Record) {
    let admission = admit(host, update, st()).expect("admitted");
    let good = carry(host.record.unwrap(), &admission, update.slot, epoch);
    (admission, good)
}

/// The same on the fresh device, into A.
fn admitted_fresh(manifest: &[u8], rotations: &[&[u8]], epoch: u32) -> (Admission, Record) {
    let record = fresh();
    admitted(
        &host(root_object(3), &record, &running_b()),
        &update(manifest, rotations, A),
        epoch,
    )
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
        let (admission, good) = admitted_fresh(&object, &[], 1);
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
        let rotations = rots(3, 5);
        // The kernel built against the new root.
        let (admission, good) = admitted_fresh(&rel(7, 0, 5, 1), &rotations, 1);
        assert_eq!(admission.admitted.root_version, 5);
        assert_eq!(admission.admitted.anchor_version, 5);
        assert_eq!(admission.placed.pending().len(), 2);
        assert_eq!(admission.placed.chain().len(), 0, "pending until good");
        assert_eq!((good.chain().len(), good.pending().len()), (2, 0));

        // A kernel built against the older root, under the newer one.
        let (admission, _) = admitted_fresh(&rel(7, 0, 3, 1), &rotations, 1);
        assert_eq!(
            (
                admission.admitted.anchor_version,
                admission.admitted.root_version
            ),
            (3, 5)
        );
    });
}

/// Key version 1 good in A at a sequence near the top of the range, as a
/// real signed manifest (the boot check needs the object).
const OLD_FLOOR: u64 = u64::MAX - 1;

fn key_1_installed() -> Vec<u8> {
    rel(OLD_FLOOR, 0, 1, 1)
}

fn key_1() -> Record {
    Record::first(
        &oracle::root_v1_object(),
        A,
        OLD_FLOOR,
        manifest_sha512(&key_1_installed()),
        1,
    )
    .expect("first")
}

#[test]
fn the_first_release_under_a_new_release_key_is_admitted_from_sequence_one() {
    big(|| {
        let record = key_1();
        let anchor = oracle::root_v1_object();
        let running = booted(&anchor, &record, A, &key_1_installed());
        let rotation = oracle::root_v2_rotation();
        let object = key_2_release(1, 0);
        let on = host(&anchor, &record, &running);
        let (admission, good) = admitted(&on, &update(&object, &[&rotation], B), 2);
        assert_eq!(admission.admitted.sequence, 1);
        assert!(record.good_sequence() > 1, "the old floor is far above");
        assert_eq!((good.good_sequence(), good.release_key_version()), (1, 2));

        // The same key's release naming a release it must be applied over.
        assert_eq!(
            refused(admit(
                &on,
                &update(&key_2_release(2, 1), &[&rotation], B),
                st()
            )),
            Refused::Object(Error::TooOldToUpgrade)
        );
        // Without its rotation it is under a key the device does not trust.
        assert_eq!(
            refused(admit(&on, &update(&object, &[], B), st())),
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
        let running = running_b();
        let object = rel(7, 3, 3, 1);
        let on = host(root_object(3), &record, &running);
        admitted(&on, &update(&object, &[], A), 1);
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

// ------------------------------------------ the running release (relay 909)

/// Relay 909's sequence. B good; `rel(7,0,3,1)` admitted into A with no
/// rotations, so A's anchor is committed; A taken to `trial` and run. A
/// release on trial admits nothing, into either slot, and `boot_root` says
/// the same. Once it is marked good it admits into the other slot only.
#[test]
fn a_release_on_trial_admits_nothing_whatever_its_anchor() {
    big(|| {
        let record = fresh();
        let seven = rel(7, 0, 3, 1);
        let admission = admit(
            &host(root_object(3), &record, &running_b()),
            &update(&seven, &[], A),
            st(),
        )
        .expect("admitted");
        let placing = step(&record, Ok(admission.placing.clone()));
        let placed = step(&placing, Ok(admission.placed.clone()));
        let trial = step(&placed, placed.trial(A));

        // The kernel in A boots: its boot check passes, with admission off.
        for record in [&placed, &trial] {
            let (root, release) = boot(root_object(3), record, A, &seven);
            assert_eq!(root.admission_off(), Some(Off::RunningNotGood));
            assert!(release.is_ok());
        }
        let running_a = booted(root_object(3), &trial, A, &seven);
        assert_eq!(running_a.slot(), A);
        let eight = rel(8, 0, 3, 1);
        for slot in [A, B] {
            assert_eq!(
                refused(admit(
                    &host(root_object(3), &trial, &running_a),
                    &update(&eight, &[], slot),
                    st(),
                )),
                Refused::Off(Off::RunningNotGood),
                "{slot:?}"
            );
        }

        // Marked good after that boot: the same running value now admits,
        // into the other slot, and never over itself.
        let good = step(&trial, trial.good(A, 1));
        let on = host(root_object(3), &good, &running_a);
        assert_eq!(
            refused(admit(&on, &update(&eight, &[], A), st())),
            Refused::TargetIsRunning
        );
        let (_, replaced) = admitted(&on, &update(&eight, &[], B), 1);

        // B no longer holds the manifest the first kernel booted from: a
        // kernel still running from that boot admits nothing.
        assert_eq!(
            refused(admit(
                &host(root_object(3), &replaced, &running_b()),
                &update(&rel(9, 0, 3, 1), &[], A),
                st(),
            )),
            Refused::Off(Off::RunningNotGood)
        );
    });
}

#[test]
fn the_running_slot_comes_only_from_its_own_boot_check() {
    big(|| {
        let (record, newer) = two_good();
        let (root_a, release_a) = boot(root_object(3), &record, A, &newer);
        let (root_b, release_b) = boot(root_object(3), &record, B, &installed());
        let (release_a, release_b) = (release_a.unwrap(), release_b.unwrap());
        assert_eq!(root_a.running(&release_a).map(|r| r.slot()), Some(A));
        assert_eq!(root_b.running(&release_b).map(|r| r.slot()), Some(B));
        // One slot's root with the other slot's boot check.
        assert_eq!(root_a.running(&release_b), None);
        assert_eq!(root_b.running(&release_a), None);
        // No record: nothing is running as far as admission goes.
        let bare = boot_root(root_object(3), None, B, st()).expect("the anchor");
        assert_eq!(bare.running(&release_b), None);

        // The compiled anchor must be the running slot's. B runs anchor 3;
        // root 5 is on the chain and verifies, and is not B's.
        let rotations = rots(3, 5);
        let fresh = fresh();
        let running = running_b();
        let (_, on_5) = admitted(
            &host(root_object(3), &fresh, &running),
            &update(&rel(7, 0, 5, 1), &rotations, A),
            1,
        );
        assert_eq!(
            refused(admit(
                &host(root_object(5), &on_5, &running),
                &update(&rel(8, 0, 5, 1), &[], A),
                st(),
            )),
            Refused::Anchor(AnchorRefusal::NotTheRunningSlots)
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
        admitted_fresh(&object, &[], 1);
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
        admitted_fresh(&rel(6, 0, 3, 1), &[], 1);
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
        let running = running_b();
        let object = rel(7, 3, 3, 1);
        let on = host(root_object(3), &record, &running);
        let late = Host {
            now: Some(1_950_000_000),
            ..on
        };
        assert_eq!(
            refused(admit(&late, &update(&object, &[], A), st())),
            Refused::Object(Error::Expired)
        );
        let unknown = Host { now: None, ..on };
        admitted(&unknown, &update(&object, &[], A), 1);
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
        let rotations = rots(3, 9);
        let (_, record) = admitted_fresh(&rel(7, 0, 9, 1), &rotations, 1);
        assert_eq!((record.base_version(), record.chain().len()), (3, 6));
        // Running B's kernel, replacing A with three more: nine above the base.
        let running = running_b();
        let on = host(root_object(3), &record, &running);
        let more = rots(9, 12);
        assert_eq!(
            refused(admit(&on, &update(&rel(8, 0, 12, 2), &more, A), st())),
            Refused::Record(Refusal::TooManyRotations { holder: B })
        );
        // Two more fit.
        let two = rots(9, 11);
        admitted(&on, &update(&rel(8, 0, 11, 2), &two, A), 2);
    });
}

#[test]
fn revocation_is_by_epoch() {
    big(|| {
        // Take A to root 11, which carries policy epoch 2.
        let rotations = rots(3, 11);
        let eleven = rel(7, 0, 11, 2);
        let (_, record) = admitted_fresh(&eleven, &rotations, 2);
        assert_eq!(record.policy_epoch(), 2);
        // A's kernel runs. A release of the old epoch, with a higher
        // sequence, is shut out.
        let running = booted(root_object(11), &record, A, &eleven);
        let on = host(root_object(11), &record, &running);
        assert_eq!(
            refused(admit(&on, &update(&rel(9, 0, 3, 1), &[], B), st())),
            Refused::Object(Error::PolicyEpoch)
        );
        admitted(&on, &update(&rel(9, 0, 11, 2), &[], B), 2);
    });
}

/// A kernel built against a root below the base. (The record's other
/// refusal at `placing`, "no other good slot", cannot be reached through
/// `admit` any more: the running slot must be good and the target must be
/// the other one. Rung 2b.1's own tests cover it.)
#[test]
fn the_record_refuses_an_anchor_below_the_base() {
    big(|| {
        let on_5 = first_on(5);
        let running = booted(root_object(5), &on_5, B, &installed_on(5));
        assert_eq!(
            refused(admit(
                &host(root_object(5), &on_5, &running),
                &update(&rel(7, 3, 3, 1), &[], A),
                st(),
            )),
            Refused::Record(Refusal::AnchorBelowBase)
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

/// `fresh()` taken to root 5 in A and good.
fn a_on_5() -> Record {
    let rotations = rots(3, 5);
    admitted_fresh(&rel(7, 0, 5, 1), &rotations, 1).1
}

/// Flip the last byte of the record's `n`th rotation (its second
/// signature), with the checksum recomputed, so only the signature is
/// wrong.
fn damage_rotation(record: &Record, n: usize) -> Record {
    let mut bytes = record.encode();
    let end = BASE_OFFSET + ROOT_OBJECT_LEN + n * ROTATION_LEN;
    bytes[end - 1] ^= 1;
    Record::decode(&reseal(bytes)).expect("the record's layout rules still hold")
}

#[test]
fn the_running_kernels_anchor_must_be_on_the_committed_chain() {
    big(|| {
        let object = rel(7, 3, 5, 1);
        let on_5 = first_on(5);
        let running_5 = booted(root_object(5), &on_5, B, &installed_on(5));
        let running_3 = running_b();
        let try_with = |anchor: &[u8], record: &Record, running: &Running| {
            refused(admit(
                &host(anchor, record, running),
                &update(&object, &[], A),
                st(),
            ))
        };
        assert_eq!(
            try_with(root_object(3), &on_5, &running_5),
            Refused::Anchor(AnchorRefusal::BelowBase)
        );
        assert_eq!(
            try_with(root_object(9), &on_5, &running_5),
            Refused::Anchor(AnchorRefusal::NotReached)
        );
        assert_eq!(
            try_with(&fork_of_3(), &fresh(), &running_3),
            Refused::Anchor(AnchorRefusal::Fork)
        );
        // An anchor that does not verify under its own pair.
        let mut bad = root_object(3).to_vec();
        *bad.last_mut().unwrap() ^= 1;
        assert_eq!(
            try_with(&bad, &fresh(), &running_3),
            Refused::Object(Error::BadSignature)
        );
        // Running a release that is placed, not yet good, whose anchor is
        // reached only by the pending rotations.
        let record = fresh();
        let rotations = rots(3, 5);
        let five = rel(7, 0, 5, 1);
        let (first, _good) = admitted(
            &host(root_object(3), &record, &running_3),
            &update(&five, &rotations, A),
            1,
        );
        let running_a = booted(root_object(5), &first.placed, A, &five);
        assert_eq!(
            try_with(root_object(5), &first.placed, &running_a),
            Refused::Off(Off::RunningNotGood)
        );
    });
}

#[test]
fn a_damaged_chain_turns_admission_off_and_trusts_the_proven_prefix() {
    big(|| {
        // Rotation 5, the last on the chain, damaged.
        let record = damage_rotation(&a_on_5(), 2);
        assert_eq!(record.chain().len(), 2);
        let running = running_b();
        // B's kernel (anchor 3): rotation 4 verifies, rotation 5 does not.
        assert_eq!(
            refused(admit(
                &host(root_object(3), &record, &running),
                &update(&rel(8, 0, 3, 1), &[], A),
                st(),
            )),
            Refused::Off(Off::ChainDamaged)
        );
        let boot = boot_root(root_object(3), Some(&record), B, st()).expect("a root");
        assert_eq!(boot.root().metadata().root_version, 4, "exactly the prefix");
        assert_eq!(boot.admission_off(), Some(Off::ChainDamaged));
        assert_eq!(boot.policy_epoch_floor(), Some(1), "the floors are kept");
        // A's kernel (anchor 5) is the record's root at 5, byte for byte:
        // the damage is in the second signature, after the root object.
        let boot = boot_root(root_object(5), Some(&record), A, st()).expect("a root");
        assert_eq!(boot.root().metadata().root_version, 5);
        assert_eq!(boot.admission_off(), None);

        // Rotation 4 damaged, with a good rotation 5 after it: the root is
        // the one before the damage, and the later rotation does not help.
        let record = damage_rotation(&a_on_5(), 1);
        let boot = boot_root(root_object(3), Some(&record), B, st()).expect("a root");
        assert_eq!(boot.root().metadata().root_version, 3);
        assert_eq!(boot.admission_off(), Some(Off::ChainDamaged));
        assert_eq!(
            refused(admit(
                &host(root_object(3), &record, &running),
                &update(&rel(8, 0, 3, 1), &[], A),
                st(),
            )),
            Refused::Off(Off::ChainDamaged)
        );
    });
}

/// The walk's loop, with a verifier that counts its calls: it stops at the
/// first failure and is not called again; a stack shortage is an error and
/// not a shorter chain.
#[test]
fn the_walk_stops_at_the_first_failure_and_a_stack_shortage_is_an_error() {
    let rotations: Vec<&[u8]> = vec![b"a", b"b", b"c", b"d", b"e"];
    let run = |fail_at: Option<(u32, Error)>| {
        let mut calls = 0;
        let result = follow(0u32, &rotations, |root, _| {
            calls += 1;
            match fail_at {
                Some((at, error)) if *root + 1 == at => Err(error),
                _ => Ok(*root + 1),
            }
        });
        (result, calls)
    };
    assert_eq!(run(None), (Ok((5, true)), 5));
    assert_eq!(
        run(Some((3, Error::BadSignature))),
        (Ok((2, false)), 3),
        "stops there"
    );
    assert_eq!(run(Some((1, Error::RootChain))), (Ok((0, false)), 1));
    assert_eq!(
        run(Some((3, Error::StackTooSmall))),
        (Err(Error::StackTooSmall), 3)
    );
}

#[test]
fn boot_root_follows_the_slots_state() {
    big(|| {
        let record = fresh();
        let rotations = rots(3, 5);
        let object = rel(7, 0, 5, 1);
        let (first, _good) = admitted(
            &host(root_object(3), &record, &running_b()),
            &update(&object, &rotations, A),
            1,
        );

        // No record: the anchor, floors unknown, admission off.
        let boot = boot_root(root_object(3), None, B, st()).expect("the anchor");
        assert_eq!(boot.root().metadata().root_version, 3);
        assert_eq!(
            (
                boot.policy_epoch_floor(),
                boot.manifest_sha512(),
                boot.admission_off()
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

        // A placed slot, and the same slot on trial: the pending rotations
        // count, for that slot only, and admission is off.
        let placed = first.placed.clone();
        let trial = step(&placed, placed.trial(A));
        for record in [&placed, &trial] {
            let boot = boot_root(root_object(5), Some(record), A, st()).expect("live");
            assert_eq!(boot.root().metadata().root_version, 5);
            assert_eq!(boot.manifest_sha512(), Some(&manifest_sha512(&object)));
            assert_eq!(boot.admission_off(), Some(Off::RunningNotGood));
        }
        let boot = boot_root(root_object(3), Some(&placed), B, st()).expect("good");
        assert_eq!(boot.root().metadata().root_version, 3, "the chain only");
        assert_eq!(boot.manifest_sha512(), Some(&manifest_sha512(&installed())));
        assert_eq!(boot.admission_off(), None);
        // A good slot whose kernel claims a root only the pending reach.
        assert_eq!(
            boot_root(root_object(5), Some(&placed), B, st()),
            Err(Refused::Anchor(AnchorRefusal::NotReached))
        );

        // Below the base, beyond the record, and a fork.
        let on_5 = first_on(5);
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
    let object = rel(7, 3, 3, 1);
    (admitted_fresh(&object, &[], 1).1, object)
}

fn boot_check(record: &Record, slot: SlotId, object: &[u8]) -> Result<(), Error> {
    boot(root_object(3), record, slot, object).1.map(|_| ())
}

#[test]
fn an_older_or_aged_slot_still_boots() {
    big(|| {
        let (record, newer) = two_good();
        assert_eq!(record.good_sequence(), 7);
        // Sequence 5 is below the floor: admission refuses it, boot does not.
        assert_eq!(boot_check(&record, B, &installed()), Ok(()));
        assert_eq!(boot_check(&record, A, &newer), Ok(()));
        let running = booted(root_object(3), &record, A, &newer);
        assert_eq!(
            refused(admit(
                &host(root_object(3), &record, &running),
                &update(&installed(), &[], B),
                st(),
            )),
            Refused::Object(Error::Rollback)
        );
        // The fixture's expiry is 1,900,000,000. The boot check has no clock.
        let _: fn(&TrustedRoot, &[u8], &Boot<'_>, StackBounds) -> Result<BootableRelease, Error> =
            verify_bootable;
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
        .root()
        .clone();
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

/// The hash is first, the stack check included (relay 909, item 3): junk
/// bytes, a wrong expected hash and no stack at all are "not the admitted
/// manifest". With the right hash and no stack, nothing is verified.
#[test]
fn the_boot_check_hashes_before_it_looks_at_the_stack() {
    big(|| {
        let root = boot_root(root_object(3), None, B, st())
            .expect("root 3")
            .root()
            .clone();
        let no_stack = StackBounds::from_lowest_address(usize::MAX);
        let check = |object: &[u8], expected: &[u8; 64]| {
            verify_bootable(
                &root,
                object,
                &Boot {
                    product: &PRODUCT,
                    platform: &PLATFORM,
                    policy_epoch_floor: 1,
                    manifest_sha512: expected,
                    anchor_version: 3,
                },
                no_stack,
            )
            .map(|_| ())
        };
        assert_eq!(check(b"junk", &[0; 64]), Err(Error::NotTheAdmittedManifest));
        let object = installed();
        assert_eq!(
            check(&object, &manifest_sha512(&object)),
            Err(Error::StackTooSmall)
        );
    });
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
        // The device: the platform alone, and the product alone.
        let mut value = rel_value(5, 0, 3, 1);
        value.platform = label("aarch64-uefi").unwrap();
        assert_eq!(
            boot_check_past_the_hash(&signed_release(&value, &release_1()), 1, 3),
            Err(Error::WrongDevice)
        );
        let mut value = rel_value(5, 0, 3, 1);
        value.product = label("otheros").unwrap();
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
