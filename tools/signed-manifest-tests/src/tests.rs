// SPDX-License-Identifier: MPL-2.0
//! The contract's tests. Section numbers are the plan's
//! (`docs/THINK-2026-12-05-ot129-2a-signed-manifest.md`, section 4).

use pq_core::mldsa87::Hedge;
use pq_core::{Entropy, EntropyError, Secret};
use signed_manifest_core::envelope::{
    Envelope, HEADER_LEN, MAX_BODY_LEN, Role, SIGNATURES_LEN, signed_message,
};
use signed_manifest_core::keys::PublicPair;
use signed_manifest_core::release::{
    Artifact, ArtifactKind, RELEASE_FIXED_LEN, ReleaseManifest, Version, label,
};
use signed_manifest_core::root::{ROOT_BODY_LEN, RootMetadata};
use signed_manifest_core::sign::{SignError, SigningPair, sign, sign_rotation};
use signed_manifest_core::verify::{Device, TrustedRoot, verify_release};
use signed_manifest_core::{Error, StackBounds};

use crate::oracle;

const BIG_STACK: usize = 16 << 20;

thread_local! {
    static STACK: std::cell::Cell<Option<StackBounds>> = const { std::cell::Cell::new(None) };
}

/// The current test thread's stack bounds; only threads started by [`big`]
/// have them.
pub(crate) fn st() -> StackBounds {
    STACK.get().expect("a signature test must run inside big()")
}

/// ML-DSA-87 needs more stack than a test thread has by default.
pub(crate) fn big<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(BIG_STACK)
        .spawn(move || {
            STACK.set(Some(StackBounds::with_remaining(BIG_STACK - 64 * 1024)));
            f()
        })
        .expect("spawn")
        .join()
        .expect("the test thread panicked")
}

fn pair(ed25519: [u8; 32], mldsa87: [u8; 32]) -> SigningPair {
    SigningPair::from_seeds(
        Secret::from_bytes(ed25519),
        Secret::from_bytes(mldsa87),
        st(),
    )
    .expect("a fixture pair")
}
pub(crate) fn root_a() -> SigningPair {
    pair(oracle::ROOT_A_ED25519_SEED, oracle::ROOT_A_MLDSA87_SEED)
}
pub(crate) fn release_1() -> SigningPair {
    pair(
        oracle::RELEASE_1_ED25519_SEED,
        oracle::RELEASE_1_MLDSA87_SEED,
    )
}
pub(crate) fn root_b() -> SigningPair {
    pair(oracle::ROOT_B_ED25519_SEED, oracle::ROOT_B_MLDSA87_SEED)
}
pub(crate) fn release_2() -> SigningPair {
    pair(
        oracle::RELEASE_2_ED25519_SEED,
        oracle::RELEASE_2_MLDSA87_SEED,
    )
}
fn root_c() -> SigningPair {
    pair([0x51; 32], [0x52; 32])
}

pub(crate) fn root_v1() -> RootMetadata {
    RootMetadata {
        root_version: 1,
        policy_epoch: 1,
        root: root_a().public(),
        release_key_version: 1,
        release: release_1().public(),
        min_release_key_version: 1,
    }
}

fn root_v2() -> RootMetadata {
    RootMetadata {
        root_version: 2,
        policy_epoch: 2,
        root: root_b().public(),
        release_key_version: 2,
        release: release_2().public(),
        min_release_key_version: 2,
    }
}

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

/// The fixture release, as a value.
pub(crate) fn manifest() -> ReleaseManifest {
    ReleaseManifest {
        release_pair_id: release_1().public().pair_id(),
        release_key_version: 1,
        policy_epoch: 1,
        kernel_root_version: 1,
        sequence: 7,
        min_installed_sequence: 3,
        product: label("logansos").unwrap(),
        platform: label("x86_64-uefi").unwrap(),
        version: Version {
            major: 0,
            minor: 1,
            patch: 2,
            build: 345,
        },
        created: 1_800_000_000,
        expires: 1_900_000_000,
        artifacts: vec![
            artifact(ArtifactKind::BootImage, "boot.iso", oracle::BOOT_ISO),
            artifact(ArtifactKind::Kernel, "kernel", oracle::KERNEL),
        ],
    }
}

pub(crate) const PRODUCT: [u8; 16] = *b"logansos\0\0\0\0\0\0\0\0";
pub(crate) const PLATFORM: [u8; 16] = *b"x86_64-uefi\0\0\0\0\0";
pub(crate) const NOW: Option<u64> = Some(1_850_000_000);

pub(crate) fn device(installed_sequence: u64, policy_epoch: u32) -> Device<'static> {
    Device {
        product: &PRODUCT,
        platform: &PLATFORM,
        installed_release_key_version: 1,
        installed_sequence,
        policy_epoch,
    }
}

fn signed(role: Role, body: &[u8], by: &SigningPair) -> Vec<u8> {
    sign(role, body, by, Hedge::Deterministic, st()).expect("sign")
}

pub(crate) fn signed_release(manifest: &ReleaseManifest, by: &SigningPair) -> Vec<u8> {
    signed(Role::Release, &manifest.encode().expect("encode"), by)
}

fn anchor() -> TrustedRoot {
    static ROOT: std::sync::LazyLock<TrustedRoot> = std::sync::LazyLock::new(|| {
        TrustedRoot::anchor(&oracle::root_v1_object(), st()).expect("the fixture root")
    });
    ROOT.clone()
}

/// Verify against the fixture root on a device that has release 5 installed.
fn check(object: &[u8]) -> Result<(), Error> {
    verify_release(&anchor(), object, &device(5, 1), NOW, st()).map(|_| ())
}

// ---- 1. The byte oracle: bodies -------------------------------------------

#[test]
fn hand_laid_bodies_match_the_encoder_and_the_decoder() {
    big(|| {
        let v1 = oracle::root_v1_body();
        assert_eq!(v1.len(), 5264);
        assert_eq!(ROOT_BODY_LEN, 5264);
        assert_eq!(root_v1().encode(), v1, "encoder, root v1");
        assert_eq!(RootMetadata::decode(&v1), Ok(root_v1()), "decoder, root v1");

        let v2 = oracle::root_v2_body();
        assert_eq!(root_v2().encode(), v2, "encoder, root v2");
        assert_eq!(RootMetadata::decode(&v2), Ok(root_v2()), "decoder, root v2");

        let release = oracle::release_body();
        assert_eq!(RELEASE_FIXED_LEN, 124);
        assert_eq!(release.len(), 124 + (2 + 8 + 8 + 64) + (2 + 6 + 8 + 64));
        assert_eq!(manifest().encode().unwrap(), release, "encoder, release");
        assert_eq!(
            ReleaseManifest::decode(&release),
            Ok(manifest()),
            "decoder, release"
        );
    });
}

// ---- 2. The byte oracle: whole objects, signatures from OpenSSL and fips204

#[test]
fn hand_laid_objects_match_the_signer_byte_for_byte() {
    big(|| {
        assert_eq!(HEADER_LEN, 16);
        assert_eq!(SIGNATURES_LEN, 4 + 32 + 64 + 4 + 32 + 4627);
        assert_eq!(SIGNATURES_LEN, 4763);

        let root = oracle::root_v1_object();
        assert_eq!(root.len(), 16 + 5264 + 4763);
        assert_eq!(signed(Role::Root, &oracle::root_v1_body(), &root_a()), root);

        let release = oracle::release_object();
        assert_eq!(
            signed(Role::Release, &oracle::release_body(), &release_1()),
            release
        );

        let rotation = oracle::root_v2_rotation();
        assert_eq!(rotation.len(), 2 * (16 + 5264 + 4763));
        assert_eq!(
            sign_rotation(&oracle::root_v2_body(), &root_b(), &root_a(), st()).unwrap(),
            rotation
        );

        // The signed message itself, and the public keys the signer derives.
        assert_eq!(
            signed_message(Role::Release, &oracle::release_body()),
            oracle::signed_message(2, &oracle::release_body())
        );
        assert_eq!(
            root_a().public().ed25519.as_slice(),
            oracle::openssl("public.root_a")
        );
        assert_eq!(
            root_a().public().mldsa87.as_slice(),
            oracle::mldsa87_public(&oracle::ROOT_A_MLDSA87_SEED)
        );
        assert_eq!(
            release_1().public().pair_id().as_slice(),
            oracle::pair_id(
                &oracle::openssl("public.release_1"),
                &oracle::mldsa87_public(&oracle::RELEASE_1_MLDSA87_SEED)
            )
        );
    });
}

/// The two objects stored for the kernel's signed-install scenarios are the
/// oracle's, byte for byte (regenerate with `examples/dump-fixture.rs`).
#[test]
fn the_stored_fixture_objects_are_the_oracles() {
    assert_eq!(
        include_bytes!("../fixtures/root_v1.neosig").as_slice(),
        oracle::root_v1_object()
    );
    assert_eq!(
        include_bytes!("../fixtures/release.neosig").as_slice(),
        oracle::release_object()
    );
}

/// The fixture, made without the code under test, is accepted by it.
#[test]
fn the_fixture_verifies() {
    big(|| {
        let root = anchor();
        assert_eq!(root.metadata(), &root_v1());
        let release =
            verify_release(&root, &oracle::release_object(), &device(5, 1), NOW, st()).unwrap();
        assert_eq!(release.manifest(), &manifest());
        release
            .check_artifact(ArtifactKind::BootImage, b"boot.iso", oracle::BOOT_ISO)
            .unwrap();
        release
            .check_artifact(ArtifactKind::Kernel, b"kernel", oracle::KERNEL)
            .unwrap();

        let next = root.advance(&oracle::root_v2_rotation(), st()).unwrap();
        assert_eq!(next.metadata(), &root_v2());
    });
}

// ---- 3. Negatives: signatures ----------------------------------------------

/// One changed bit anywhere in a release object is refused: every byte of the
/// header, body, tags, key identifiers and the Ed25519 signature, and a
/// spread of the ML-DSA-87 signature.
#[test]
fn any_altered_byte_is_refused() {
    big(|| {
        let object = oracle::release_object();
        let dense = HEADER_LEN + oracle::release_body().len() + 4 + 32 + 64 + 4 + 32;
        let positions = (0..dense)
            .chain((dense..object.len()).step_by(41))
            .chain([object.len() - 1]);
        let root = anchor();
        let mut checked = 0;
        for position in positions {
            let mut altered = object.clone();
            altered[position] ^= 0x04;
            let result = verify_release(&root, &altered, &device(5, 1), NOW, st());
            assert!(
                result.is_err(),
                "byte {position} altered and still accepted"
            );
            checked += 1;
        }
        assert!(checked > 500);
    });
}

/// Where each signature slot starts in an object with this body.
pub(crate) fn slots(body_len: usize) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
    let ed25519 = HEADER_LEN + body_len;
    let mldsa87 = ed25519 + 4 + 32 + 64;
    (ed25519..mldsa87, mldsa87..mldsa87 + 4 + 32 + 4627)
}

/// Both signatures are required: a valid one beside a missing, foreign or
/// transplanted one is refused, whichever slot it is.
#[test]
fn one_valid_signature_is_never_enough() {
    big(|| {
        let body = oracle::release_body();
        let good = oracle::release_object();
        let (ed25519, mldsa87) = slots(body.len());
        assert_eq!(check(&good), Ok(()));

        // The same body signed by another pair: each slot is a valid
        // signature, by the wrong key.
        let foreign = signed(Role::Release, &body, &release_2());
        // Another body signed by the right pair.
        let mut other = manifest();
        other.sequence = 8;
        let other = signed_release(&other, &release_1());

        for (name, slot) in [("Ed25519", ed25519.clone()), ("ML-DSA-87", mldsa87.clone())] {
            // Zeroed signature bytes.
            let mut object = good.clone();
            object[slot.start + 36..slot.end].fill(0);
            assert_eq!(check(&object), Err(Error::BadSignature), "{name} zeroed");

            // The slot taken whole from the foreign pair's object.
            let mut object = good.clone();
            object[slot.clone()].copy_from_slice(&foreign[slot.clone()]);
            assert_eq!(
                check(&object),
                Err(Error::BadSignature),
                "{name} by a foreign key"
            );

            // The foreign signature under the right key's identifier.
            let mut object = good.clone();
            object[slot.start + 36..slot.end].copy_from_slice(&foreign[slot.start + 36..slot.end]);
            assert_eq!(
                check(&object),
                Err(Error::BadSignature),
                "{name} foreign, id forged"
            );

            // The right key's signature over a different body.
            let mut object = good.clone();
            object[slot.clone()].copy_from_slice(&other[slot.clone()]);
            assert_eq!(
                check(&object),
                Err(Error::BadSignature),
                "{name} over another body"
            );
        }

        // A foreign pair's object, complete and self-consistent, is not the
        // authorised pair's.
        assert_eq!(check(&foreign), Err(Error::BadSignature));
    });
}

/// A signature made for one role is not a signature for the other, and the
/// root pair does not sign releases.
#[test]
fn roles_are_separate() {
    big(|| {
        // The release pair signs the fixture body as if it were root metadata.
        let as_root = signed(Role::Root, &oracle::release_body(), &release_1());
        assert_eq!(check(&as_root), Err(Error::WrongRole));
        // Re-labelled as a release, the signatures no longer cover it.
        let mut relabelled = as_root.clone();
        relabelled[10] = 2;
        assert_eq!(check(&relabelled), Err(Error::BadSignature));

        // A release object is not root metadata, whatever its role byte says.
        let release = oracle::release_object();
        assert_eq!(
            TrustedRoot::anchor(&release, st()).err(),
            Some(Error::WrongRole)
        );
        let root_as_release = signed(Role::Release, &oracle::root_v1_body(), &root_a());
        let mut relabelled = root_as_release.clone();
        relabelled[10] = 1;
        assert_eq!(
            TrustedRoot::anchor(&relabelled, st()).err(),
            Some(Error::BadSignature)
        );

        // The root pair signing a release manifest: refused twice over.
        let by_root = signed(Role::Release, &oracle::release_body(), &root_a());
        assert_eq!(check(&by_root), Err(Error::BadSignature));
        let mut names_root = manifest();
        names_root.release_pair_id = root_a().public().pair_id();
        assert_eq!(
            check(&signed_release(&names_root, &root_a())),
            Err(Error::UntrustedReleaseKey)
        );
    });
}

// ---- 3. Negatives: policy --------------------------------------------------

#[test]
fn rollback_epoch_device_and_expiry() {
    big(|| {
        let root = anchor();
        let object = oracle::release_object(); // sequence 7, applies over 3 and up
        let run = |device: Device<'_>, now| {
            verify_release(&root, &object, &device, now, st()).map(|_| ())
        };

        for installed in [3, 4, 5, 6] {
            assert_eq!(
                run(device(installed, 1), NOW),
                Ok(()),
                "installed {installed}"
            );
        }
        assert_eq!(
            run(device(7, 1), NOW),
            Err(Error::Rollback),
            "the same release again"
        );
        assert_eq!(run(device(8, 1), NOW), Err(Error::Rollback));
        assert_eq!(run(device(u64::MAX, 1), NOW), Err(Error::Rollback));
        assert_eq!(run(device(2, 1), NOW), Err(Error::TooOldToUpgrade));
        assert_eq!(run(device(0, 1), NOW), Err(Error::TooOldToUpgrade));

        assert_eq!(run(device(5, 0), NOW), Ok(()));
        assert_eq!(run(device(5, 2), NOW), Err(Error::PolicyEpoch));

        let other_product = *b"otheros\0\0\0\0\0\0\0\0\0";
        let other_platform = *b"aarch64-uefi\0\0\0\0";
        let mut wrong = device(5, 1);
        wrong.product = &other_product;
        assert_eq!(run(wrong, NOW), Err(Error::WrongDevice));
        let mut wrong = device(5, 1);
        wrong.platform = &other_platform;
        assert_eq!(run(wrong, NOW), Err(Error::WrongDevice));

        assert_eq!(
            run(device(5, 1), Some(1_900_000_000)),
            Ok(()),
            "the last valid second"
        );
        assert_eq!(run(device(5, 1), Some(1_900_000_001)), Err(Error::Expired));
        // No clock: expiry can't be checked, and isn't.
        assert_eq!(run(device(5, 1), None), Ok(()));

        // A manifest with no expiry never expires; a fresh device takes a
        // release that applies over nothing.
        let mut open = manifest();
        open.expires = 0;
        open.min_installed_sequence = 0;
        let open = signed_release(&open, &release_1());
        let mut fresh = device(0, 0);
        fresh.installed_release_key_version = 0;
        assert!(verify_release(&root, &open, &fresh, Some(u64::MAX), st()).is_ok());
        // The fixture release applies over 3 and up: not a first install.
        assert_eq!(run(fresh, NOW), Err(Error::TooOldToUpgrade));
    });
}

#[test]
fn release_keys_follow_the_root() {
    big(|| {
        let v1 = anchor();
        let v2 = v1.advance(&oracle::root_v2_rotation(), st()).unwrap();
        let on = |root: &TrustedRoot, object: &[u8]| {
            verify_release(root, object, &device(5, 1), NOW, st()).map(|_| ())
        };

        // Under root v2 the first release key is retired.
        assert_eq!(
            on(&v2, &oracle::release_object()),
            Err(Error::UntrustedReleaseKey)
        );

        // The second release key, at its version and the root's epoch.
        let mut next = manifest();
        next.release_pair_id = release_2().public().pair_id();
        next.release_key_version = 2;
        next.policy_epoch = 2;
        // The device is at key version 1, so this release is the first
        // under a new one: it may not name a release it applies over.
        assert_eq!(
            on(&v2, &signed_release(&next, &release_2())),
            Err(Error::TooOldToUpgrade)
        );
        next.min_installed_sequence = 0;
        let good = signed_release(&next, &release_2());
        assert_eq!(on(&v2, &good), Ok(()));
        // It is not valid under the old root.
        assert_eq!(on(&v1, &good), Err(Error::UntrustedReleaseKey));

        // The right pair claiming another key version, either way.
        for version in [1, 3] {
            let mut wrong = next.clone();
            wrong.release_key_version = version;
            assert_eq!(
                on(&v2, &signed_release(&wrong, &release_2())),
                Err(Error::UntrustedReleaseKey),
                "key version {version}"
            );
        }
        // A manifest below the root's policy epoch.
        let mut old_epoch = next.clone();
        old_epoch.policy_epoch = 1;
        assert_eq!(
            on(&v2, &signed_release(&old_epoch, &release_2())),
            Err(Error::PolicyEpoch)
        );
        // The retired pair signing at the new version.
        let mut stolen = next.clone();
        stolen.release_pair_id = release_1().public().pair_id();
        assert_eq!(
            on(&v2, &signed_release(&stolen, &release_1())),
            Err(Error::UntrustedReleaseKey)
        );
    });
}

// ---- 3. Negatives: the root chain ------------------------------------------

/// Split a rotation object into its two envelopes.
/// The kernel root version (the release's kernel's compiled anchor) may be
/// the root the manifest is verified under or an older one, never a newer
/// one, and never zero.
#[test]
fn the_kernels_root_is_not_newer_than_the_trusted_root() {
    big(|| {
        let dev = device(5, 1);
        let with = |kernel_root_version: u32| {
            let mut m = manifest();
            m.kernel_root_version = kernel_root_version;
            m
        };
        // Under root 1: 1 is accepted, 2 and the largest value are not.
        let under_1 = |v| {
            verify_release(
                &anchor(),
                &signed_release(&with(v), &release_1()),
                &dev,
                NOW,
                st(),
            )
            .map(|r| r.manifest().kernel_root_version)
        };
        assert_eq!(under_1(1), Ok(1));
        assert_eq!(under_1(2), Err(Error::KernelRoot));
        assert_eq!(under_1(u32::MAX), Err(Error::KernelRoot));
        // Zero cannot be encoded, so it cannot be signed.
        assert_eq!(with(0).encode(), Err(Error::Malformed));

        // Under root 2 (release pair 2, key version 2, epoch 2): a kernel
        // built against root 1 or root 2 is accepted, against root 3 is not.
        let root_2 = anchor().advance(&oracle::root_v2_rotation(), st()).unwrap();
        let under_2 = |v| {
            let mut m = with(v);
            m.release_pair_id = release_2().public().pair_id();
            m.release_key_version = 2;
            m.policy_epoch = 2;
            // The first release under key version 2 on this device.
            m.min_installed_sequence = 0;
            verify_release(&root_2, &signed_release(&m, &release_2()), &dev, NOW, st())
                .map(|r| r.manifest().kernel_root_version)
        };
        assert_eq!(under_2(1), Ok(1));
        assert_eq!(under_2(2), Ok(2));
        assert_eq!(under_2(3), Err(Error::KernelRoot));

        // The field is signed: changing it in a signed object breaks both
        // signatures, so it is refused as a bad signature, not as a rule.
        let mut object = oracle::release_object();
        let at = signed_manifest_core::envelope::HEADER_LEN + 40;
        assert_eq!(object[at], 1);
        object[at] = 2;
        assert_eq!(check(&object), Err(Error::BadSignature));
    });
}

fn halves(rotation: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let (first, second) = rotation.split_at(rotation.len() / 2);
    (first.to_vec(), second.to_vec())
}

#[test]
fn a_rotation_needs_both_roots_and_both_algorithms() {
    big(|| {
        let root = anchor();
        let rotation = oracle::root_v2_rotation();
        let (by_new, by_old) = halves(&rotation);
        let (ed25519, mldsa87) = slots(ROOT_BODY_LEN);
        let refused = Some(Error::BadSignature);
        assert!(root.advance(&rotation, st()).is_ok());

        // Only the new root, or only the old one.
        assert_eq!(
            root.advance(&[by_new.clone(), by_new.clone()].concat(), st())
                .err(),
            refused
        );
        assert_eq!(
            root.advance(&[by_old.clone(), by_old.clone()].concat(), st())
                .err(),
            refused
        );
        // The two envelopes in the wrong order.
        assert_eq!(
            root.advance(&[by_old.clone(), by_new.clone()].concat(), st())
                .err(),
            refused
        );

        // One algorithm from each root, in either envelope.
        for slot in [ed25519, mldsa87] {
            let mut mixed_new = by_new.clone();
            mixed_new[slot.clone()].copy_from_slice(&by_old[slot.clone()]);
            assert_eq!(
                root.advance(&[mixed_new, by_old.clone()].concat(), st())
                    .err(),
                refused
            );
            let mut mixed_old = by_old.clone();
            mixed_old[slot.clone()].copy_from_slice(&by_new[slot.clone()]);
            assert_eq!(
                root.advance(&[by_new.clone(), mixed_old].concat(), st())
                    .err(),
                refused
            );
        }

        // A stranger's pair in place of the old root.
        let body = oracle::root_v2_body();
        let by_stranger = sign_rotation(&body, &root_b(), &root_c(), st()).unwrap();
        assert_eq!(root.advance(&by_stranger, st()).err(), refused);

        // One envelope alone, a third envelope, a trailing byte.
        assert_eq!(root.advance(&by_new, st()).err(), Some(Error::Malformed));
        assert_eq!(
            root.advance(&[rotation.clone(), by_old.clone()].concat(), st())
                .err(),
            Some(Error::Malformed)
        );
        assert_eq!(
            root.advance(&[rotation.clone(), vec![0]].concat(), st())
                .err(),
            Some(Error::Malformed)
        );

        // Two envelopes over different bodies.
        let mut other = root_v2();
        other.policy_epoch = 3;
        let other_by_old = signed(Role::Root, &other.encode(), &root_a());
        assert_eq!(
            root.advance(&[by_new.clone(), other_by_old].concat(), st())
                .err(),
            Some(Error::Malformed)
        );

        // The anchor takes one envelope, signed by the pair it names.
        assert_eq!(
            TrustedRoot::anchor(&rotation, st()).err(),
            Some(Error::Malformed)
        );
        let by_wrong_pair = signed(Role::Root, &oracle::root_v1_body(), &root_b());
        assert_eq!(TrustedRoot::anchor(&by_wrong_pair, st()).err(), refused);
    });
}

#[test]
fn a_rotation_moves_one_version_and_nothing_goes_down() {
    big(|| {
        let v1 = anchor();
        let v2 = v1.advance(&oracle::root_v2_rotation(), st()).unwrap();
        // From v2 (root B, release pair 2 at key version 2, epoch 2).
        let step = |change: &dyn Fn(&mut RootMetadata)| {
            let mut next = root_v2();
            next.root_version = 3;
            next.root = root_c().public();
            change(&mut next);
            let rotation = sign_rotation(&next.encode(), &root_c(), &root_b(), st()).unwrap();
            v2.advance(&rotation, st()).map(|r| r.metadata().clone())
        };

        assert!(step(&|_| {}).is_ok(), "a plain rotation to a new root pair");
        assert_eq!(
            step(&|n| n.root_version = 2).err(),
            Some(Error::RootChain),
            "same version"
        );
        assert_eq!(
            step(&|n| n.root_version = 4).err(),
            Some(Error::RootChain),
            "a gap"
        );
        assert_eq!(
            step(&|n| n.root_version = 1).err(),
            Some(Error::RootChain),
            "backwards"
        );
        assert_eq!(
            step(&|n| n.policy_epoch = 1).err(),
            Some(Error::RootChain),
            "epoch down"
        );
        assert!(step(&|n| n.policy_epoch = 9).is_ok(), "epoch up");

        // The release key: a new pair needs a new version, and a new version
        // needs a new pair.
        assert_eq!(
            step(&|n| n.release = release_1().public()).err(),
            Some(Error::RootChain),
            "pair changed, version kept"
        );
        assert_eq!(
            step(&|n| n.release_key_version = 3).err(),
            Some(Error::RootChain),
            "version raised, pair kept"
        );
        assert!(
            step(&|n| {
                n.release = release_1().public();
                n.release_key_version = 3;
            })
            .is_ok()
        );
        assert_eq!(
            step(&|n| {
                n.release = release_1().public();
                n.release_key_version = 1;
                n.min_release_key_version = 1;
            })
            .err(),
            Some(Error::RootChain),
            "key version down"
        );
        assert_eq!(
            step(&|n| n.min_release_key_version = 1).err(),
            Some(Error::RootChain),
            "a retired key version accepted again"
        );

        // The chain is applied in order or not at all.
        let v3 = {
            let mut next = root_v2();
            next.root_version = 3;
            next.root = root_c().public();
            sign_rotation(&next.encode(), &root_c(), &root_b(), st()).unwrap()
        };
        let to_v2 = oracle::root_v2_rotation();
        assert_eq!(
            v1.advance_all(&[&to_v2, &v3], st())
                .unwrap()
                .metadata()
                .root_version,
            3
        );
        assert!(v1.advance_all(&[&v3, &to_v2], st()).is_err());
        assert!(v1.advance(&v3, st()).is_err(), "v1 can't jump to v3");
        assert_eq!(v1.advance_all(&[], st()).unwrap(), v1);
    });
}

#[test]
fn root_metadata_rules() {
    big(|| {
        let refused = |change: &dyn Fn(&mut RootMetadata)| {
            let mut metadata = root_v1();
            change(&mut metadata);
            let object = signed(Role::Root, &metadata.encode(), &root_a());
            TrustedRoot::anchor(&object, st()).err()
        };
        assert_eq!(refused(&|_| {}), None);
        assert_eq!(refused(&|m| m.root_version = 0), Some(Error::Malformed));
        assert_eq!(
            refused(&|m| m.release_key_version = 0),
            Some(Error::Malformed)
        );
        assert_eq!(
            refused(&|m| m.min_release_key_version = 0),
            Some(Error::Malformed)
        );
        assert_eq!(
            refused(&|m| m.min_release_key_version = 2),
            Some(Error::Malformed)
        );
        // The root pair may not also be the release pair, whole or in part.
        assert_eq!(
            refused(&|m| m.release = root_a().public()),
            Some(Error::Malformed)
        );
        assert_eq!(
            refused(&|m| m.release.ed25519 = root_a().public().ed25519),
            Some(Error::Malformed)
        );
        assert_eq!(
            refused(&|m| m.release.mldsa87 = root_a().public().mldsa87),
            Some(Error::Malformed)
        );
        // A body one byte short or long.
        let body = oracle::root_v1_body();
        assert_eq!(
            RootMetadata::decode(&body[..body.len() - 1]),
            Err(Error::Malformed)
        );
        assert_eq!(
            RootMetadata::decode(&[body.clone(), vec![0]].concat()),
            Err(Error::Malformed)
        );
        // An Ed25519 key that is not a point on the curve verifies nothing.
        let mut bad_key = root_v1();
        bad_key.root.ed25519 = [0xff; 32];
        let object = signed(Role::Root, &bad_key.encode(), &root_a());
        assert_eq!(
            TrustedRoot::anchor(&object, st()).err(),
            Some(Error::BadSignature)
        );
    });
}

// ---- 3. Negatives: structure -----------------------------------------------

/// A body the encoder refuses is one the decoder refuses, even correctly
/// signed.
#[test]
fn manifest_rules() {
    big(|| {
        let refused = |change: &dyn Fn(&mut ReleaseManifest)| {
            let mut m = manifest();
            change(&mut m);
            m.encode().err()
        };
        let malformed = Some(Error::Malformed);
        assert_eq!(refused(&|_| {}), None);
        assert_eq!(refused(&|m| m.sequence = 0), malformed);
        assert_eq!(refused(&|m| m.min_installed_sequence = 7), malformed);
        assert_eq!(refused(&|m| m.min_installed_sequence = 8), malformed);
        assert_eq!(refused(&|m| m.release_key_version = 0), malformed);
        assert_eq!(refused(&|m| m.expires = m.created - 1), malformed);
        assert_eq!(refused(&|m| m.artifacts.clear()), malformed);
        assert_eq!(
            refused(&|m| m.artifacts.swap(0, 1)),
            malformed,
            "misordered"
        );
        assert_eq!(
            refused(&|m| m.artifacts[1] = m.artifacts[0].clone()),
            malformed,
            "duplicate"
        );
        assert_eq!(refused(&|m| m.artifacts[0].name.clear()), malformed);
        assert_eq!(
            refused(&|m| m.artifacts[0].name = vec![b'a'; 65]),
            malformed
        );
        assert_eq!(refused(&|m| m.artifacts[0].name = vec![b'a'; 64]), None);
        for bad in [
            &b"Boot.iso"[..],
            b"boot iso",
            b"boot/iso",
            b"../boot",
            b"boot\0iso",
            "bööt".as_bytes(),
        ] {
            assert_eq!(
                refused(&|m| m.artifacts[0].name = bad.to_vec()),
                malformed,
                "{bad:?}"
            );
        }
        assert_eq!(refused(&|m| m.product = [0; 16]), malformed);
        assert_eq!(
            refused(&|m| m.product = *b"logansos\0\0\0\0\0\0\0x"),
            malformed,
            "bytes after padding"
        );
        assert_eq!(
            refused(&|m| m.platform = *b"X86_64-uefi\0\0\0\0\0"),
            malformed
        );
        assert_eq!(
            refused(&|m| {
                m.artifacts = (0..257)
                    .map(|i| artifact(ArtifactKind::Model, &format!("m{i:04}"), b"x"))
                    .collect();
            }),
            malformed
        );
        assert_eq!(label("logansos"), Some(PRODUCT));
        assert_eq!(label(""), None);
        assert_eq!(label("seventeen-letters"), None);
        assert_eq!(label("UPPER"), None);

        // The same rules through the verifier, on correctly signed bodies
        // that only a hand-made encoder would produce.
        let good = oracle::release_body();
        let with = |edit: &dyn Fn(&mut Vec<u8>)| {
            let mut body = good.clone();
            edit(&mut body);
            check(&signed(Role::Release, &body, &release_1()))
        };
        assert_eq!(with(&|_| {}), Ok(()));
        assert_eq!(with(&|b| b[44] = 0), Err(Error::Malformed), "sequence 0");
        assert_eq!(
            with(&|b| b[40] = 0),
            Err(Error::Malformed),
            "kernel root version 0"
        );
        assert_eq!(
            with(&|b| b[40] = 2),
            Err(Error::KernelRoot),
            "a kernel built against root 2, verified under root 1"
        );
        assert_eq!(
            with(&|b| b[43] = 1),
            Err(Error::KernelRoot),
            "the field's high byte counts"
        );
        assert_eq!(
            with(&|b| b[122] = 3),
            Err(Error::Malformed),
            "count says three"
        );
        assert_eq!(
            with(&|b| b[122] = 1),
            Err(Error::Malformed),
            "count says one: bytes left over"
        );
        assert_eq!(with(&|b| b[122] = 0), Err(Error::Malformed), "count zero");
        assert_eq!(
            with(&|b| b[124] = 6),
            Err(Error::Unsupported),
            "unknown artifact kind"
        );
        assert_eq!(with(&|b| b[124] = 0), Err(Error::Unsupported));
        assert_eq!(
            with(&|b| b[124] = 3),
            Err(Error::Malformed),
            "kind 3 before kind 2"
        );
        assert_eq!(
            with(&|b| b[126] = b'B'),
            Err(Error::Malformed),
            "upper case in a name"
        );
        assert_eq!(
            with(&|b| b[121] = 0x01),
            Err(Error::Unsupported),
            "digest tag names Ed25519"
        );
        assert_eq!(
            with(&|b| b[118] = 2),
            Err(Error::Unsupported),
            "digest tag version 2"
        );
        assert_eq!(
            with(&|b| b[68] = b'x'),
            Err(Error::WrongDevice),
            "another product"
        );
        assert_eq!(
            with(&|b| b[75] = b'x'),
            Err(Error::Malformed),
            "bytes after the padding"
        );
        assert_eq!(
            with(&|b| b.push(0)),
            Err(Error::Malformed),
            "a trailing byte"
        );
        assert_eq!(with(&|b| b.truncate(b.len() - 1)), Err(Error::Malformed));
    });
}

#[test]
fn envelope_rules() {
    big(|| {
        let good = oracle::release_object();
        let body_len = oracle::release_body().len();
        let with = |edit: &dyn Fn(&mut Vec<u8>)| {
            let mut object = good.clone();
            edit(&mut object);
            check(&object)
        };
        assert_eq!(with(&|o| o[0] = b'M'), Err(Error::Malformed), "magic");
        assert_eq!(
            with(&|o| o[8] = 2),
            Err(Error::Unsupported),
            "envelope version 2"
        );
        assert_eq!(
            with(&|o| o[9] = 1),
            Err(Error::Unsupported),
            "envelope version 257"
        );
        assert_eq!(with(&|o| o[10] = 3), Err(Error::Unsupported), "role 3");
        assert_eq!(with(&|o| o[10] = 0), Err(Error::Unsupported), "role 0");
        assert_eq!(with(&|o| o[11] = 1), Err(Error::Malformed), "reserved byte");
        assert_eq!(
            with(&|o| o.push(0)),
            Err(Error::Malformed),
            "a trailing byte"
        );
        assert_eq!(
            with(&|o| o[14] = 0xff),
            Err(Error::Malformed),
            "a body length past the limit"
        );

        // The signature slots: exactly Ed25519, then ML-DSA-87.
        let first_tag = HEADER_LEN + body_len;
        let second_tag = first_tag + 4 + 32 + 64;
        assert_eq!(
            with(&|o| o[first_tag + 2] = 0x02),
            Err(Error::Unsupported),
            "ML-DSA-87 first"
        );
        assert_eq!(
            with(&|o| o[second_tag + 2] = 0x01),
            Err(Error::Unsupported),
            "Ed25519 second"
        );
        assert_eq!(
            with(&|o| o[first_tag] = 2),
            Err(Error::Unsupported),
            "tag version 2"
        );
        assert_eq!(
            with(&|o| o[second_tag + 1] = 1),
            Err(Error::Unsupported),
            "tag reserved byte"
        );
        assert_eq!(
            with(&|o| o[second_tag + 3] = 0x09),
            Err(Error::Unsupported),
            "unknown algorithm"
        );

        // Every truncation is refused, and none panics.
        for len in 0..good.len() {
            assert!(
                check(&good[..len]).is_err(),
                "accepted when cut to {len} bytes"
            );
            assert!(TrustedRoot::anchor(&good[..len], st()).is_err());
        }
        let root = oracle::root_v1_object();
        for len in (0..root.len()).step_by(7) {
            assert!(
                TrustedRoot::anchor(&root[..len], st()).is_err(),
                "root cut to {len} bytes"
            );
        }

        // The signer refuses a body no verifier would take.
        let too_long = vec![0u8; MAX_BODY_LEN + 1];
        assert_eq!(
            sign(
                Role::Release,
                &too_long,
                &release_1(),
                Hedge::Deterministic,
                st()
            )
            .err(),
            Some(SignError::BodyTooLong)
        );
    });
}

// ---- 4. One encoding per object ---------------------------------------------

struct Mutator(u64);
impl Mutator {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

/// Whatever the decoders accept re-encodes to the bytes they were given:
/// there is no second encoding of any object. 60 000 mutated inputs each.
#[test]
fn every_accepted_object_has_one_encoding() {
    big(|| {
        let mut rng = Mutator(0x6d61_6e69_6665_7374);
        let mut mutate = |bytes: &[u8]| {
            let mut out = bytes.to_vec();
            for _ in 0..=(rng.next() % 3) {
                let at = (rng.next() % out.len() as u64) as usize;
                match rng.next() % 4 {
                    0 => out[at] ^= 1 << (rng.next() % 8),
                    1 => out[at] = rng.next() as u8,
                    2 => out.truncate(at),
                    _ => out.insert(at, rng.next() as u8),
                }
                if out.is_empty() {
                    break;
                }
            }
            out
        };

        let release = oracle::release_body();
        let root = oracle::root_v1_body();
        let object = oracle::release_object();
        let mut accepted = [0usize; 3];
        for _ in 0..60_000 {
            let body = mutate(&release);
            if let Ok(manifest) = ReleaseManifest::decode(&body) {
                assert_eq!(manifest.encode().unwrap(), body);
                accepted[0] += 1;
            }
            let body = mutate(&root);
            if let Ok(metadata) = RootMetadata::decode(&body) {
                assert_eq!(metadata.encode(), body);
                accepted[1] += 1;
            }
            let bytes = mutate(&object);
            if let Ok(envelope) = Envelope::decode(&bytes) {
                assert_eq!(envelope.encode(), bytes);
                accepted[2] += 1;
            }
        }
        // The run must exercise the property, not only reject everything.
        assert!(accepted.iter().all(|n| *n > 1000), "accepted {accepted:?}");

        for good in [oracle::root_v1_object(), oracle::release_object()] {
            assert_eq!(Envelope::decode(&good).unwrap().encode(), good);
        }
    });
}

// ---- 5. Splice ---------------------------------------------------------------

#[test]
fn two_valid_releases_do_not_combine() {
    big(|| {
        let root = anchor();
        let new_kernel = b"kernel, the next one";
        let mut second = manifest();
        second.sequence = 8;
        second.artifacts[1] = artifact(ArtifactKind::Kernel, "kernel", new_kernel);
        let first_object = oracle::release_object();
        let second_object = signed_release(&second, &release_1());
        let first = verify_release(&root, &first_object, &device(5, 1), NOW, st()).unwrap();
        let second = verify_release(&root, &second_object, &device(5, 1), NOW, st()).unwrap();

        // An artifact from one release is not an artifact of the other.
        assert_eq!(
            first.check_artifact(ArtifactKind::Kernel, b"kernel", new_kernel),
            Err(Error::ArtifactMismatch)
        );
        assert_eq!(
            second.check_artifact(ArtifactKind::Kernel, b"kernel", oracle::KERNEL),
            Err(Error::ArtifactMismatch)
        );
        second
            .check_artifact(ArtifactKind::Kernel, b"kernel", new_kernel)
            .unwrap();

        // One release's body under the other's signatures.
        let first_body_len = oracle::release_body().len();
        let mut spliced = first_object[..HEADER_LEN + first_body_len].to_vec();
        spliced.extend_from_slice(&second_object[second_object.len() - SIGNATURES_LEN..]);
        assert_eq!(check(&spliced), Err(Error::BadSignature));

        // One artifact entry moved from the second body into the first.
        let mut body = oracle::release_body();
        let entry = 2 + 6 + 8 + 64;
        let at = body.len() - entry;
        let from = second_object[HEADER_LEN..].len() - SIGNATURES_LEN - entry;
        body[at..].copy_from_slice(&second_object[HEADER_LEN + from..HEADER_LEN + from + entry]);
        let mut spliced = first_object.clone();
        spliced[HEADER_LEN..HEADER_LEN + body.len()].copy_from_slice(&body);
        assert_eq!(check(&spliced), Err(Error::BadSignature));
    });
}

// ---- Artifacts ---------------------------------------------------------------

#[test]
fn artifacts_are_checked_by_length_and_digest() {
    big(|| {
        let release = verify_release(
            &anchor(),
            &oracle::release_object(),
            &device(5, 1),
            NOW,
            st(),
        )
        .unwrap();
        let boot =
            |bytes: &[u8]| release.check_artifact(ArtifactKind::BootImage, b"boot.iso", bytes);
        let mismatch = Err(Error::ArtifactMismatch);
        assert_eq!(boot(oracle::BOOT_ISO), Ok(()));
        assert_eq!(
            boot(b"boot image byteS"),
            mismatch,
            "same length, other bytes"
        );
        assert_eq!(boot(b"boot image byte"), mismatch, "short");
        assert_eq!(boot(b"boot image bytes!"), mismatch, "long");
        assert_eq!(boot(b""), mismatch);
        // The kernel's bytes are not the boot image.
        assert_eq!(boot(oracle::KERNEL), mismatch);

        let unknown = Some(Error::UnknownArtifact);
        assert_eq!(
            release.begin(ArtifactKind::Kernel, b"boot.iso").err(),
            unknown,
            "wrong kind"
        );
        assert_eq!(
            release.begin(ArtifactKind::BootImage, b"boot").err(),
            unknown
        );
        assert_eq!(release.begin(ArtifactKind::Model, b"kernel").err(), unknown);

        // In pieces: the same answer, and too many bytes fails at once.
        let mut check = release.begin(ArtifactKind::BootImage, b"boot.iso").unwrap();
        for chunk in oracle::BOOT_ISO.chunks(5) {
            check.update(chunk).unwrap();
        }
        assert_eq!(check.finish(), Ok(()));
        let mut check = release.begin(ArtifactKind::BootImage, b"boot.iso").unwrap();
        check.update(oracle::BOOT_ISO).unwrap();
        assert_eq!(check.update(b"!"), mismatch);
        let mut check = release.begin(ArtifactKind::BootImage, b"boot.iso").unwrap();
        check.update(&oracle::BOOT_ISO[..10]).unwrap();
        assert_eq!(check.finish(), mismatch, "stopped early");
    });
}

// ---- The signer --------------------------------------------------------------

struct Counter(u8);
impl Entropy for Counter {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), EntropyError> {
        for byte in out {
            self.0 = self.0.wrapping_mul(31).wrapping_add(7);
            *byte = self.0;
        }
        Ok(())
    }
}
struct Broken;
impl Entropy for Broken {
    fn fill(&mut self, _: &mut [u8]) -> Result<(), EntropyError> {
        Err(EntropyError)
    }
}

#[test]
fn the_signer_uses_its_randomness_and_fails_without_it() {
    big(|| {
        let body = oracle::release_body();
        let hedged = sign(
            Role::Release,
            &body,
            &release_1(),
            Hedge::Random(&mut Counter(1)),
            st(),
        )
        .unwrap();
        assert_ne!(
            hedged,
            oracle::release_object(),
            "a hedged signature is not the deterministic one"
        );
        assert_eq!(check(&hedged), Ok(()));
        // The Ed25519 half is deterministic either way.
        let (ed25519, _) = slots(body.len());
        assert_eq!(hedged[ed25519.clone()], oracle::release_object()[ed25519]);

        assert_eq!(
            sign(
                Role::Release,
                &body,
                &release_1(),
                Hedge::Random(&mut Broken),
                st()
            )
            .err(),
            Some(SignError::Primitive(pq_core::Error::Entropy))
        );
        assert!(matches!(
            SigningPair::generate(&mut Broken, st()),
            Err(SignError::Primitive(pq_core::Error::Entropy))
        ));

        // A generated pair signs what its public half verifies.
        let fresh = SigningPair::generate(&mut Counter(9), st()).unwrap();
        let other = SigningPair::generate(&mut Counter(10), st()).unwrap();
        let public: PublicPair = fresh.public();
        assert_ne!(public, other.public());
        let mut metadata = root_v1();
        metadata.root = public;
        let object = signed(Role::Root, &metadata.encode(), &fresh);
        assert_eq!(
            TrustedRoot::anchor(&object, st()).unwrap().metadata(),
            &metadata
        );
    });
}

// ---- Stack ---------------------------------------------------------------------

/// With too little stack, every verifying entry point says so before reading
/// the object, and never calls it a bad signature. The signer refuses too.
#[test]
fn too_little_stack_is_an_error_of_its_own() {
    big(|| {
        let root = anchor();
        let object = oracle::release_object();
        let rotation = oracle::root_v2_rotation();
        let body = oracle::release_body();
        let release = release_1();
        let small = StackBounds::with_remaining(64 * 1024);
        let refused = Some(Error::StackTooSmall);

        assert_eq!(
            TrustedRoot::anchor(&oracle::root_v1_object(), small).err(),
            refused
        );
        assert_eq!(root.advance(&rotation, small).err(), refused);
        assert_eq!(root.advance_all(&[&rotation], small).err(), refused);
        assert_eq!(
            verify_release(&root, &object, &device(5, 1), NOW, small).err(),
            refused
        );
        // Garbage in, same answer: the stack is checked before the object.
        assert_eq!(
            verify_release(&root, b"junk", &device(5, 1), NOW, small).err(),
            refused
        );
        assert_eq!(TrustedRoot::anchor(b"junk", small).err(), refused);

        let stack_error = Some(SignError::Primitive(pq_core::Error::StackTooSmall));
        assert_eq!(
            sign(Role::Release, &body, &release, Hedge::Deterministic, small).err(),
            stack_error
        );
        assert!(matches!(
            SigningPair::from_seeds(
                Secret::from_bytes([1; 32]),
                Secret::from_bytes([2; 32]),
                small
            ),
            Err(SignError::Primitive(pq_core::Error::StackTooSmall))
        ));

        // The published budget is enough.
        let enough =
            StackBounds::with_remaining(signed_manifest_core::verify::STACK_BYTES + 16 * 1024);
        assert!(verify_release(&root, &object, &device(5, 1), NOW, enough).is_ok());
    });
}
