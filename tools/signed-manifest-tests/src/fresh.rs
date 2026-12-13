// SPDX-License-Identifier: MPL-2.0
//! Host tests for fresh-install admission and the two-way inventory
//! (OT-129 rung 2b.3, first half).

use signed_manifest_core::Error;
use signed_manifest_core::admit::{AnchorRefusal, Refused, manifest_sha512};
use signed_manifest_core::envelope::HEADER_LEN;
use signed_manifest_core::fresh::{
    Fresh, FreshAdmission, InventoryError, Item, admit_fresh, admit_fresh_under, check_inventory,
};
use signed_manifest_core::release::{Artifact, ArtifactKind, ReleaseManifest, label};
use signed_manifest_core::trust::{LiveState, Record, Slot, SlotId};
use signed_manifest_core::verify::TrustedRoot;

use crate::tests::{
    NOW, PLATFORM, PRODUCT, big, manifest, release_1, release_2, signed_release, slots, st,
};
use crate::trust::{metadata, root_object};

// ---------------------------------------------------------------- fixtures

const KERNEL: &[u8] = b"the kernel file";
const TABLE: &[u8] = b"the install table, 512 bytes in the real bundle";
const ESP: &[u8] = b"the ESP image";
const MODEL: &[u8] = b"the pinned model";

fn sha512(bytes: &[u8]) -> [u8; 64] {
    use sha2::Digest;
    sha2::Sha512::digest(bytes).into()
}

fn artifact(kind: ArtifactKind, name: &str, content: &[u8]) -> Artifact {
    Artifact {
        kind,
        name: name.as_bytes().to_vec(),
        length: content.len() as u64,
        digest: sha512(content),
    }
}

/// What the fixture installer would install, in manifest order (by kind,
/// then name).
fn items() -> Vec<Item<'static>> {
    vec![
        Item {
            kind: ArtifactKind::BootImage,
            name: b"esp.512",
            bytes: ESP,
        },
        Item {
            kind: ArtifactKind::BootImage,
            name: b"install.table",
            bytes: TABLE,
        },
        Item {
            kind: ArtifactKind::Kernel,
            name: b"kernel",
            bytes: KERNEL,
        },
        Item {
            kind: ArtifactKind::Model,
            name: b"model",
            bytes: MODEL,
        },
    ]
}

/// A first release: sequence 5, applies over nothing, built against root
/// 3, epoch 1, naming exactly `items()`.
fn value() -> ReleaseManifest {
    ReleaseManifest {
        sequence: 5,
        min_installed_sequence: 0,
        kernel_root_version: 3,
        policy_epoch: 1,
        artifacts: items()
            .iter()
            .map(|i| artifact(i.kind, core::str::from_utf8(i.name).unwrap(), i.bytes))
            .collect(),
        ..manifest()
    }
}

fn object() -> Vec<u8> {
    signed_release(&value(), &release_1())
}

fn fresh<'a>(anchor: &'a [u8], manifest: &'a [u8]) -> Fresh<'a> {
    Fresh {
        anchor,
        manifest,
        product: &PRODUCT,
        platform: &PLATFORM,
        now: NOW,
    }
}

fn try_on(anchor: &[u8], manifest: &[u8]) -> Result<FreshAdmission, Refused> {
    admit_fresh(&fresh(anchor, manifest), st())
}

fn refused(manifest: &[u8]) -> Refused {
    try_on(root_object(3), manifest).expect_err("should be refused")
}

fn refused_value(change: impl FnOnce(&mut ReleaseManifest)) -> Refused {
    let mut v = value();
    change(&mut v);
    refused(&signed_release(&v, &release_1()))
}

// ---------------------------------------------------------------- admission

#[test]
fn a_first_release_is_admitted_with_the_first_record() {
    big(|| {
        let object = object();
        let admitted = try_on(root_object(3), &object).expect("admitted");
        assert_eq!(admitted.release.manifest(), &value());

        // The record is exactly what rung 2b.1 builds for a first install,
        // and it passes that rung's own check.
        let record = &admitted.record;
        let expected =
            Record::first(root_object(3), SlotId::A, 5, manifest_sha512(&object), 1).unwrap();
        assert_eq!(record.encode(), expected.encode());
        record.check().expect("a consistent record");
        assert_eq!(record.base(), root_object(3));
        assert_eq!(record.base_version(), 3);
        assert_eq!(record.good_sequence(), 5);
        assert_eq!(record.policy_epoch(), metadata(3).policy_epoch);
        assert_eq!(
            record.release_key_version(),
            metadata(3).release_key_version
        );
        assert_eq!(record.chain().len(), 0);
        assert_eq!(record.pending().len(), 0);
        match record.slot(SlotId::A) {
            Slot::Live { state, release, .. } => {
                assert_eq!(*state, LiveState::Good);
                assert_eq!(release.sequence, 5);
                assert_eq!(release.manifest_sha512, manifest_sha512(&object));
                assert_eq!(release.anchor_version, 3);
                assert_eq!(release.root_version, 3);
            }
            other => panic!("slot A is {other:?}"),
        }
        assert!(matches!(record.slot(SlotId::B), Slot::Empty));
        // It survives its own encoding.
        assert_eq!(
            Record::decode(&record.encode()).unwrap().encode(),
            record.encode()
        );
    });
}

#[test]
fn the_two_step_form_gives_the_same_answer() {
    big(|| {
        let object = object();
        let root = TrustedRoot::anchor(root_object(3), st()).unwrap();
        let two = admit_fresh_under(&root, &fresh(root_object(3), &object), st()).unwrap();
        let one = try_on(root_object(3), &object).unwrap();
        assert_eq!(two.record.encode(), one.record.encode());
        assert_eq!(two.release.manifest(), one.release.manifest());

        // A root that is not the anchor object's own root is refused: the
        // record would name a base the signatures were not checked under.
        // Root 4 keeps root 3's release key, so the manifest itself
        // verifies under it.
        let other = TrustedRoot::anchor(root_object(4), st()).unwrap();
        let mut v = value();
        v.kernel_root_version = 4;
        let built_for_4 = signed_release(&v, &release_1());
        assert_eq!(
            admit_fresh_under(&other, &fresh(root_object(3), &built_for_4), st()).unwrap_err(),
            Refused::Anchor(AnchorRefusal::Fork)
        );
        // The same manifest under its own anchor is admitted.
        try_on(root_object(4), &built_for_4).expect("admitted on root 4");
    });
}

#[test]
fn the_anchor_must_verify() {
    big(|| {
        let object = object();
        // A release where the anchor should be.
        assert_eq!(
            try_on(&object, &object).unwrap_err(),
            Refused::Object(Error::WrongRole)
        );
        // An anchor with one signature bit changed.
        let mut bad = root_object(3).to_vec();
        let last = bad.len() - 1;
        bad[last] ^= 1;
        assert_eq!(
            try_on(&bad, &object).unwrap_err(),
            Refused::Object(Error::BadSignature)
        );
        assert_eq!(
            try_on(&[], &object).unwrap_err(),
            Refused::Object(Error::Malformed)
        );
    });
}

#[test]
fn both_signatures_are_needed() {
    big(|| {
        let object = object();
        let body_len = object.len() - HEADER_LEN - (4 + 32 + 64) - (4 + 32 + 4627);
        let (ed25519, mldsa87) = slots(body_len);
        for slot in [ed25519, mldsa87] {
            let mut bad = object.clone();
            bad[slot.end - 1] ^= 1;
            assert_eq!(refused(&bad), Refused::Object(Error::BadSignature));
        }
        // One changed body byte.
        let mut bad = object.clone();
        bad[HEADER_LEN + 40] ^= 1;
        assert!(matches!(refused(&bad), Refused::Object(_)));
    });
}

#[test]
fn wrong_key_or_role() {
    big(|| {
        // Signed by another pair, claiming the trusted pair's identifier.
        assert_eq!(
            refused(&signed_release(&value(), &release_2())),
            Refused::Object(Error::BadSignature)
        );
        // Signed by another pair and saying so.
        let mut other = value();
        other.release_pair_id = release_2().public().pair_id();
        assert_eq!(
            refused(&signed_release(&other, &release_2())),
            Refused::Object(Error::UntrustedReleaseKey)
        );
        // A root object where the release is expected.
        assert_eq!(refused(root_object(3)), Refused::Object(Error::WrongRole));
    });
}

#[test]
fn epoch_product_platform_and_expiry() {
    big(|| {
        assert_eq!(
            refused_value(|v| v.policy_epoch = 2),
            Refused::Object(Error::PolicyEpoch)
        );
        assert_eq!(
            refused_value(|v| v.platform = label("aarch64-uefi").unwrap()),
            Refused::Object(Error::WrongDevice)
        );
        assert_eq!(
            refused_value(|v| v.product = label("otheros").unwrap()),
            Refused::Object(Error::WrongDevice)
        );
        // Expired, with a confirmed clock; admitted when the time is not
        // known (the rule rung 2a set).
        let object = object();
        let late = Fresh {
            now: Some(1_950_000_000),
            ..fresh(root_object(3), &object)
        };
        assert_eq!(
            admit_fresh(&late, st()).unwrap_err(),
            Refused::Object(Error::Expired)
        );
        let unknown = Fresh {
            now: None,
            ..fresh(root_object(3), &object)
        };
        admit_fresh(&unknown, st()).expect("admitted without a clock");
        // Another device's labels.
        let elsewhere = Fresh {
            platform: &label("aarch64-uefi").unwrap(),
            ..fresh(root_object(3), &object)
        };
        assert_eq!(
            admit_fresh(&elsewhere, st()).unwrap_err(),
            Refused::Object(Error::WrongDevice)
        );
    });
}

#[test]
fn the_release_must_be_built_against_exactly_this_anchor() {
    big(|| {
        // Built against an older root: rung 2a accepts it, a fresh install
        // does not.
        for older in [1, 2] {
            assert_eq!(
                refused_value(|v| v.kernel_root_version = older),
                Refused::Object(Error::NotThisKernel)
            );
        }
        // Built against a newer root than the anchor: rung 2a's own gate.
        assert_eq!(
            refused_value(|v| v.kernel_root_version = 4),
            Refused::Object(Error::KernelRoot)
        );
    });
}

#[test]
fn a_release_that_must_be_applied_over_another_is_not_a_first_install() {
    big(|| {
        for over in [1, 4] {
            assert_eq!(
                refused_value(|v| v.min_installed_sequence = over),
                Refused::Object(Error::TooOldToUpgrade)
            );
        }
        // Any sequence from 1 is a first install's, and becomes the floor.
        for sequence in [1, 5, u64::MAX - 1] {
            let mut v = value();
            v.sequence = sequence;
            let admitted = try_on(root_object(3), &signed_release(&v, &release_1())).unwrap();
            assert_eq!(admitted.record.good_sequence(), sequence);
        }
    });
}

#[test]
fn too_little_stack_is_an_error_not_a_verdict() {
    let small = signed_manifest_core::StackBounds::with_remaining(64 * 1024);
    assert_eq!(
        admit_fresh(&fresh(root_object(3), &[]), small).unwrap_err(),
        Refused::Object(Error::StackTooSmall)
    );
}

// ---------------------------------------------------------------- inventory

fn verified() -> signed_manifest_core::verify::VerifiedRelease {
    try_on(root_object(3), &object()).unwrap().release
}

#[test]
fn the_inventory_matches_in_both_directions() {
    big(|| {
        let release = verified();
        let all = items();
        assert_eq!(check_inventory(&release, &all), Ok(()));
        // Order does not matter.
        let mut reversed = all.clone();
        reversed.reverse();
        assert_eq!(check_inventory(&release, &reversed), Ok(()));

        // An item the manifest does not name: by name, and by kind.
        let mut extra = all.clone();
        extra.push(Item {
            kind: ArtifactKind::Model,
            name: b"vocab",
            bytes: b"x",
        });
        assert_eq!(
            check_inventory(&release, &extra),
            Err(InventoryError::NotInManifest { index: 4 })
        );
        let mut kind = all.clone();
        kind[2].kind = ArtifactKind::BootImage;
        assert_eq!(
            check_inventory(&release, &kind),
            Err(InventoryError::NotInManifest { index: 2 })
        );

        // An artifact of the manifest that is not among the items, for
        // each one in turn.
        for missing in 0..all.len() {
            let mut fewer = all.clone();
            fewer.remove(missing);
            assert_eq!(
                check_inventory(&release, &fewer),
                Err(InventoryError::NotPresent { index: missing })
            );
        }
        assert_eq!(
            check_inventory(&release, &[]),
            Err(InventoryError::NotPresent { index: 0 })
        );

        // Wrong content: one bit, one byte longer, one byte shorter, empty.
        let mut flipped = MODEL.to_vec();
        flipped[0] ^= 1;
        let mut longer = MODEL.to_vec();
        longer.push(0);
        for bytes in [&flipped[..], &longer[..], &MODEL[..MODEL.len() - 1], &[]] {
            let mut wrong = all.clone();
            wrong[3].bytes = bytes;
            assert_eq!(
                check_inventory(&release, &wrong),
                Err(InventoryError::Mismatch { index: 3 })
            );
        }
        // Two items swapped under each other's names. Both are wrong; the
        // smaller one is hashed first, so it is the one reported.
        let mut swapped = all.clone();
        swapped[0].bytes = TABLE;
        swapped[1].bytes = ESP;
        assert!(ESP.len() < TABLE.len());
        assert_eq!(
            check_inventory(&release, &swapped),
            Err(InventoryError::Mismatch { index: 1 })
        );

        // Names are settled before anything is hashed: with a wrong file
        // and a list that does not match, the list is what is reported,
        // wherever the wrong file is.
        let mut both = all.clone();
        both[0].bytes = b"not the ESP";
        both.push(Item {
            kind: ArtifactKind::Model,
            name: b"vocab",
            bytes: b"x",
        });
        assert_eq!(
            check_inventory(&release, &both),
            Err(InventoryError::NotInManifest { index: 4 })
        );
        let mut both = all.clone();
        both[0].bytes = b"not the ESP";
        both.remove(3);
        assert_eq!(
            check_inventory(&release, &both),
            Err(InventoryError::NotPresent { index: 3 })
        );
        let mut both = all.clone();
        both[0].bytes = b"not the ESP";
        both.push(all[2]);
        assert_eq!(
            check_inventory(&release, &both),
            Err(InventoryError::Duplicate { index: 4 })
        );
        // The smallest wrong file is the one reported, whatever the order
        // the items are given in.
        let mut two = all.clone();
        two[2].bytes = b"a longer wrong kernel, hashed second";
        two[3].bytes = b"short";
        assert_eq!(
            check_inventory(&release, &two),
            Err(InventoryError::Mismatch { index: 3 })
        );
        two.swap(2, 3);
        assert_eq!(
            check_inventory(&release, &two),
            Err(InventoryError::Mismatch { index: 2 })
        );
        // Equal lengths keep the order the items were given in.
        let mut ties = all.clone();
        ties[1].bytes = b"same!";
        ties[3].bytes = b"same?";
        assert_eq!(
            check_inventory(&release, &ties),
            Err(InventoryError::Mismatch { index: 1 })
        );
        // Every item wrong, largest first: the last one given is smallest.
        let wrong: [&[u8]; 4] = [b"dddd", b"ccc", b"bb", b"a"];
        let mut every = all.clone();
        for (item, bytes) in every.iter_mut().zip(wrong) {
            item.bytes = bytes;
        }
        assert_eq!(
            check_inventory(&release, &every),
            Err(InventoryError::Mismatch { index: 3 })
        );

        // The same artifact twice, in place of one that is then missing
        // and as an addition.
        let mut twice = all.clone();
        twice[3] = all[2];
        assert_eq!(
            check_inventory(&release, &twice),
            Err(InventoryError::Duplicate { index: 3 })
        );
        let mut added = all.clone();
        added.push(all[0]);
        assert_eq!(
            check_inventory(&release, &added),
            Err(InventoryError::Duplicate { index: 4 })
        );
    });
}

#[test]
fn a_manifest_with_one_artifact_matches_only_that_one() {
    big(|| {
        let mut v = value();
        v.artifacts.truncate(1);
        let release = try_on(root_object(3), &signed_release(&v, &release_1()))
            .unwrap()
            .release;
        assert_eq!(check_inventory(&release, &items()[..1]), Ok(()));
        assert_eq!(
            check_inventory(&release, &items()[..2]),
            Err(InventoryError::NotInManifest { index: 1 })
        );
        assert_eq!(
            check_inventory(&release, &[]),
            Err(InventoryError::NotPresent { index: 0 })
        );
    });
}

#[test]
fn the_same_name_under_two_kinds_is_two_artifacts() {
    big(|| {
        let mut v = value();
        v.artifacts = vec![
            artifact(ArtifactKind::BootImage, "kernel", ESP),
            artifact(ArtifactKind::Kernel, "kernel", KERNEL),
        ];
        let release = try_on(root_object(3), &signed_release(&v, &release_1()))
            .unwrap()
            .release;
        let boot = Item {
            kind: ArtifactKind::BootImage,
            name: b"kernel",
            bytes: ESP,
        };
        let kernel = Item {
            kind: ArtifactKind::Kernel,
            name: b"kernel",
            bytes: KERNEL,
        };
        assert_eq!(check_inventory(&release, &[boot, kernel]), Ok(()));
        assert_eq!(
            check_inventory(&release, &[boot]),
            Err(InventoryError::NotPresent { index: 1 })
        );
        assert_eq!(
            check_inventory(&release, &[kernel]),
            Err(InventoryError::NotPresent { index: 0 })
        );
    });
}
