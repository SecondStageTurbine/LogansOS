// SPDX-License-Identifier: MPL-2.0
//! OT-129 rung 2b.3: the signed release manifest of an install medium
//! (`docs/THINK-2026-12-13-ot129-2b3-install-admission.md`, 3.2; what it
//! names is `kernel/src/install_manifest_logic.rs`).
//!
//! Build order, each step using only what came before: the bundle, its
//! BLAKE3 pin, the kernel (which carries the pin and the trust anchor), then
//! this manifest (which names the kernel), then the image. The manifest is
//! a second boot module, [`MODULE_REL`]; the pin does not cover it, its two
//! signatures do.
//!
//! Test images are signed with the fixture's release pair under the
//! fixture's root ([`TEST_ANCHOR_REL`]). A product image must never be: the
//! product build refuses that anchor ([`refuse_test_anchor_in_product`]).

use std::fs;
use std::path::{Path, PathBuf};

use pq_core::Secret;
use pq_core::mldsa87::{Hedge, StackBounds};
use sha2::{Digest, Sha512};
use signed_manifest_core::envelope::Role;
use signed_manifest_core::fresh::{Fresh, admit_fresh, check_inventory};
use signed_manifest_core::release::{Artifact, ReleaseManifest, Version, label};
use signed_manifest_core::sign::{SigningPair, sign};
use signed_manifest_core::verify::TrustedRoot;

use crate::install_bundle_logic as bundle;
use crate::install_manifest_logic as logic;

/// Where the image carries the manifest, relative to the ISO root
/// (`install_manifest_logic::MANIFEST_MODULE`).
pub const MODULE_REL: &str = "install/manifest";
/// Where the scenario's plan disk carries the manifests that must each be
/// refused ([`test_pack`]): this magic, a `u32` length, then the pack. The
/// image itself has no room for another module.
pub const PLAN_PACK_OFFSET: usize = 4096;
pub const PLAN_PACK_MAGIC: &[u8; 8] = b"NEOPACK1";
/// The environment variable a `signed-install` kernel build reads the path
/// of its trust anchor (a root metadata object) from.
pub const ANCHOR_ENV: &str = "LOGANSOS_TRUST_ANCHOR";
/// The test root, as the host oracle builds it
/// (`tools/signed-manifest-tests`, `the_stored_fixture_objects_are_the_oracles`).
pub const TEST_ANCHOR_REL: &str = "tools/signed-manifest-tests/fixtures/root_v1.neosig";
/// The fixture's release pair 1 (`oracle::RELEASE_1_*_SEED`): public test
/// keys, in the repository. Never a product key.
const TEST_RELEASE_SEEDS: ([u8; 32], [u8; 32]) = ([0x21; 32], [0x22; 32]);
/// The fixture's release pair 2: a pair the test root does not name.
const TEST_OTHER_SEEDS: ([u8; 32], [u8; 32]) = ([0x41; 32], [0x42; 32]);
/// A fixed creation time, so the same inputs give the same manifest.
const CREATED: u64 = 1_800_000_000;
/// Signing needs about 220 KiB of stack; verification about 105 KiB.
const BIG_STACK: usize = 16 << 20;

pub fn test_anchor_path() -> PathBuf {
    crate::workspace_root().join(TEST_ANCHOR_REL)
}

fn on_big_stack<T: Send + 'static>(
    f: impl FnOnce(StackBounds) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    std::thread::Builder::new()
        .stack_size(BIG_STACK)
        .spawn(move || f(StackBounds::with_remaining(BIG_STACK - (1 << 20))))
        .map_err(|e| format!("spawn: {e}"))?
        .join()
        .map_err(|_| "the signing thread panicked".to_string())?
}

/// Everything an install medium would install, read back from where the
/// image was staged.
#[derive(Clone)]
pub struct Medium {
    pub bundle: Vec<u8>,
    /// (slot file name, bytes), kernel first.
    pub deployment: Vec<(String, Vec<u8>)>,
    /// (`/neofs/` file name, bytes): the staged model and vocab modules.
    pub pinned: Vec<(String, Vec<u8>)>,
}

impl Medium {
    /// Read the staged ISO root: the bundle, the kernel, the four userland
    /// modules, and every file under `models/` and `vocab/`.
    pub fn from_staging(staging: &Path) -> Result<Self, String> {
        let read =
            |path: PathBuf| fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()));
        let bundle = read(staging.join(crate::install_bundle::MODULE_REL))?;
        let mut deployment = vec![(
            logic::KERNEL_FILE.to_string(),
            read(staging.join("boot/kernel"))?,
        )];
        for name in ["neo-init", "neo-worker", "neo-shell", "neo-arthur"] {
            deployment.push((name.to_string(), read(staging.join("modules").join(name))?));
        }
        let mut pinned = Vec::new();
        for dir in ["models", "vocab"] {
            let dir = staging.join(dir);
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            let mut names: Vec<_> = entries
                .filter_map(|e| e.ok())
                .filter(|e| e.path().is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            for name in names {
                let bytes = read(dir.join(&name))?;
                pinned.push((name, bytes));
            }
        }
        Ok(Self {
            bundle,
            deployment,
            pinned,
        })
    }

    /// The manifest's artifact list for this medium, in the manifest's
    /// order (by kind, then name).
    pub fn artifacts(&self) -> Result<Vec<Artifact>, String> {
        let parts = bundle::installer_manifest(&self.bundle)
            .map_err(|e| format!("install bundle manifest: {e:?}"))?;
        let deployment: Vec<(&str, &[u8])> = self
            .deployment
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let pinned: Vec<(&str, &[u8])> = self
            .pinned
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let items = logic::items(&self.bundle, &parts, &deployment, &pinned)
            .map_err(|e| format!("install medium: {e:?}"))?;
        let mut artifacts: Vec<Artifact> = items
            .iter()
            .map(|item| Artifact {
                kind: item.kind,
                name: item.name.to_vec(),
                length: item.bytes.len() as u64,
                digest: Sha512::digest(item.bytes).into(),
            })
            .collect();
        artifacts.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
        Ok(artifacts)
    }
}

/// What a test manifest changes, to be refused for one reason.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    /// The medium's own, valid manifest.
    Valid,
    /// Signed by a release pair the anchor does not name, and saying so.
    WrongRoot,
    /// Another platform, correctly signed.
    WrongPlatform,
    /// One installed item left out (the last artifact).
    Omits,
    /// One item named that the medium does not carry.
    Extra,
}

/// The manifest object for `medium` under `anchor`, signed with the test
/// release pair. Deterministic.
pub fn build(anchor: &[u8], medium: &Medium, variant: Variant) -> Result<Vec<u8>, String> {
    let mut artifacts = medium.artifacts()?;
    let anchor = anchor.to_vec();
    on_big_stack(move |stack| {
        let root = TrustedRoot::anchor(&anchor, stack)
            .map_err(|e| format!("the trust anchor does not verify: {e:?}"))?;
        let root = root.metadata();
        let seeds = if variant == Variant::WrongRoot {
            TEST_OTHER_SEEDS
        } else {
            TEST_RELEASE_SEEDS
        };
        let pair = SigningPair::from_seeds(
            Secret::copy_from(&seeds.0),
            Secret::copy_from(&seeds.1),
            stack,
        )
        .map_err(|e| format!("release pair: {e:?}"))?;
        if variant != Variant::WrongRoot && pair.public().pair_id() != root.release.pair_id() {
            return Err(
                "the trust anchor does not name the test release pair; this builder signs \
                 test images only"
                    .to_string(),
            );
        }
        match variant {
            Variant::Omits => {
                artifacts.pop();
            }
            Variant::Extra => {
                // Sorts last: the highest kind, a name above every file's.
                artifacts.push(Artifact {
                    kind: signed_manifest_core::release::ArtifactKind::Model,
                    name: b"zz-not-on-the-medium".to_vec(),
                    length: 1,
                    digest: Sha512::digest(b"x").into(),
                });
            }
            _ => {}
        }
        let platform = if variant == Variant::WrongPlatform {
            "aarch64-uefi"
        } else {
            logic::PLATFORM
        };
        let manifest = ReleaseManifest {
            release_pair_id: pair.public().pair_id(),
            release_key_version: root.release_key_version,
            policy_epoch: root.policy_epoch,
            kernel_root_version: root.root_version,
            sequence: 1,
            min_installed_sequence: 0,
            product: label(logic::PRODUCT).ok_or("product label")?,
            platform: label(platform).ok_or("platform label")?,
            version: Version {
                major: 0,
                minor: 0,
                patch: 1,
                build: 0,
            },
            created: CREATED,
            expires: 0,
            artifacts,
        };
        let body = manifest
            .encode()
            .map_err(|e| format!("the manifest does not encode: {e:?}"))?;
        sign(Role::Release, &body, &pair, Hedge::Deterministic, stack)
            .map_err(|e| format!("sign: {e:?}"))
    })
}

/// Refuse a staged manifest that does not verify under the image's anchor
/// as a fresh install, or does not match the medium in both directions.
/// The same two functions the installer runs.
pub fn check_staged(anchor: &[u8], object: &[u8], medium: &Medium) -> Result<(), String> {
    let (anchor, object, medium) = (anchor.to_vec(), object.to_vec(), medium.clone());
    on_big_stack(move |stack| {
        let product = label(logic::PRODUCT).ok_or("product label")?;
        let platform = label(logic::PLATFORM).ok_or("platform label")?;
        let admitted = admit_fresh(
            &Fresh {
                anchor: &anchor,
                manifest: &object,
                product: &product,
                platform: &platform,
                now: None,
            },
            stack,
        )
        .map_err(|e| {
            format!("the install manifest is not admitted under the image's anchor: {e:?}")
        })?;
        let parts = bundle::installer_manifest(&medium.bundle)
            .map_err(|e| format!("install bundle manifest: {e:?}"))?;
        let deployment: Vec<(&str, &[u8])> = medium
            .deployment
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let pinned: Vec<(&str, &[u8])> = medium
            .pinned
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let items = logic::items(&medium.bundle, &parts, &deployment, &pinned)
            .map_err(|e| format!("install medium: {e:?}"))?;
        check_inventory(&admitted.release, &items)
            .map_err(|e| format!("the install manifest does not match the medium: {e:?}"))
    })
}

/// The scenario's pack of manifests that must each be refused: a count,
/// then each object behind its length (both `u32`, little-endian), in the
/// order wrong root, wrong platform, omits an item, names an extra item.
pub fn test_pack(anchor: &[u8], medium: &Medium) -> Result<Vec<u8>, String> {
    let variants = [
        Variant::WrongRoot,
        Variant::WrongPlatform,
        Variant::Omits,
        Variant::Extra,
    ];
    let mut out = (variants.len() as u32).to_le_bytes().to_vec();
    for variant in variants {
        let object = build(anchor, medium, variant)?;
        if check_staged(anchor, &object, medium).is_ok() {
            return Err(format!("the {variant:?} test manifest was admitted"));
        }
        out.extend_from_slice(&(object.len() as u32).to_le_bytes());
        out.extend_from_slice(&object);
    }
    Ok(out)
}

/// A product image must not trust the test root. `anchor` is the root
/// object the product kernel would be built against.
pub fn refuse_test_anchor_in_product(anchor: &[u8]) -> Result<(), String> {
    let test = fs::read(test_anchor_path())
        .map_err(|e| format!("read {}: {e}", test_anchor_path().display()))?;
    if anchor == test {
        return Err(
            "a product image must not be built against the test root (its keys are in the \
             repository); give it the product root"
                .to_string(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use signed_manifest_core::envelope::Envelope;

    /// A `NEOINST1` bundle laid out by hand from the format's table
    /// (`kernel/src/install_bundle_logic.rs`): a 32-byte header, five
    /// 96-byte rows, then the parts, contiguous from byte 512.
    const PARTS: [(&str, u32, &[u8]); 5] = [
        ("esp-512", 1, b"e51"),
        ("esp-4096", 1, b"e409"),
        ("slots-512", 2, b"s512_"),
        ("slots-4096", 2, b"s4096_"),
        ("neofs-seed", 1, b"seed___"),
    ];

    fn hand_laid_bundle() -> Vec<u8> {
        let mut b = vec![0u8; 512];
        b[0..8].copy_from_slice(b"NEOINST1");
        b[8..12].copy_from_slice(&1u32.to_le_bytes());
        b[12..16].copy_from_slice(&5u32.to_le_bytes());
        b[16..24].copy_from_slice(&537u64.to_le_bytes());
        let mut offset = 512u64;
        for (i, (name, kind, bytes)) in PARTS.iter().enumerate() {
            let row = 32 + i * 96;
            b[row..row + name.len()].copy_from_slice(name.as_bytes());
            b[row + 32..row + 36].copy_from_slice(&kind.to_le_bytes());
            b[row + 40..row + 48].copy_from_slice(&offset.to_le_bytes());
            b[row + 48..row + 56].copy_from_slice(&(bytes.len() as u64).to_le_bytes());
            b[row + 56..row + 64].copy_from_slice(&(bytes.len() as u64).to_le_bytes());
            b[row + 64..row + 96].copy_from_slice(blake3::hash(bytes).as_bytes());
            offset += bytes.len() as u64;
        }
        for (_, _, bytes) in PARTS {
            b.extend_from_slice(bytes);
        }
        assert_eq!(b.len(), 537);
        b
    }

    fn medium() -> Medium {
        let file = |name: &str, bytes: &[u8]| (name.to_string(), bytes.to_vec());
        Medium {
            bundle: hand_laid_bundle(),
            deployment: vec![
                file("kernel", b"KERNEL"),
                file("neo-init", b"init"),
                file("neo-worker", b"worker"),
                file("neo-shell", b"shell"),
                file("neo-arthur", b"arthur"),
            ],
            pinned: vec![file("m.neom", b"model"), file("m.vocb", b"vocab")],
        }
    }

    /// The manifest's entries for that medium, written out by hand: kind,
    /// name, length, SHA-512. In the manifest's order (kind, then name as
    /// bytes). The digests are Python `hashlib`'s for the contents above;
    /// the table's is computed here over the hand-laid 512 bytes.
    const EXPECTED: [(u8, &str, u64, &str); 12] = [
        (
            1,
            "esp.4096",
            4,
            "825e0144f921346439556887b4fd9ba50d65a266722dd6306a61b647e694947a64719c2476ddb921fdb06400b8d22c8bd278c7b9a06a832cbf05b277bd86dc73",
        ),
        (
            1,
            "esp.512",
            3,
            "aafd8d6f067de9ce75484b3e093f4f32b735c86d6134350659118be405f4bf96b4fe78dfc0d0b7f398027a5433a8c90caded772ca382981a641b829636ebd83e",
        ),
        // (1, "install.table", 512, ...) sits here: see the test.
        (
            1,
            "slots.4096",
            6,
            "f40bebbb756794787a80bba7ee4f23e7d1a4c52b24ac6e1b9b49fb80aa7c91c1caa627993ede2e5c4bb0c293ccde96603d506b29dcd1054a0ec3833fa17a1589",
        ),
        (
            1,
            "slots.512",
            5,
            "243de1fd03a9507fd6d7f37da099fab912c5f27a3e6ebee728e0afe4a4fe296bffc53fe64dc6d9cae38f87e34ebbc7a2ac85a094b7ac62561dd368f260b191cd",
        ),
        (
            2,
            "kernel",
            6,
            "6f8a8451145e737c2d1b0f650ffe4b9456d2b4757b537fb63cac5e7a5cbfc57d839ade41578fb09c377c8eabfa7642d706a3ed5c752cf3196a602a009d33420f",
        ),
        (
            3,
            "seed",
            7,
            "86c850c6285be99837462d8c8fd7237a4d013bb49b82c269ea9be551fb96fd3b34fedc295f89d950b11ff0815881883aae62fcbe7e1947a50553aedec15d01ea",
        ),
        (
            4,
            "neo-arthur",
            6,
            "37f54e5060eb37b19de5165431366210aaeb6a5260791e09ee4615c6b86927892e37a84bbcbdeac58284cf993a84c6c4e44f7447f8256b7119e5460ce06435be",
        ),
        (
            4,
            "neo-init",
            4,
            "b7730a4e905d04c9371b7e94b52aec652931d7da22838a29d5d38458c1ac0db39ad48c584b107edd69478e37e825d80f45e2b9d159b8ee8abc8b5eebee9e1ac1",
        ),
        (
            4,
            "neo-shell",
            5,
            "1df7179e501eb567369c1043d7841957c0843f731a5d7f4426640d918054dca57e7ad87de1b846b0be86f31be7aaaa604d76976453c08577e5c13fb6dd8986dc",
        ),
        (
            4,
            "neo-worker",
            6,
            "43c6fffaa75a48fdf6aeec373647a3b6a05890f3689e686bbc3a7c0f90b051e5a5c41e2665165dfbc24da1d2f972630bea94439b2ba6dc2f3b2a1373d4d7724f",
        ),
        (
            5,
            "m.neom",
            5,
            "0444e9677f6fa85162b4e7ad6abc45dcc1980a0125d0327db5616104e17918c68f63a8e8f3b24301d9f33e2ae0aa586df975a138f68ff05147ad0b154e2f45e5",
        ),
        (
            5,
            "m.vocb",
            5,
            "ef5c103a3396bebfef608b4f37e5e82c8522fa00d73ffbdc19e7938976526fe86686ca4cf63b254c6a6b5de7df7acbc5fdfc7f24fecf454708e16d50ea67d0a9",
        ),
    ];

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn expected() -> Vec<(u8, String, u64, String)> {
        let table = hex(&Sha512::digest(&hand_laid_bundle()[..512]));
        let mut out: Vec<_> = EXPECTED
            .iter()
            .map(|(k, n, l, d)| (*k, n.to_string(), *l, d.to_string()))
            .collect();
        out.insert(2, (1, "install.table".to_string(), 512, table));
        out
    }

    fn listed(artifacts: &[Artifact]) -> Vec<(u8, String, u64, String)> {
        artifacts
            .iter()
            .map(|a| {
                (
                    a.kind as u8,
                    String::from_utf8(a.name.clone()).unwrap(),
                    a.length,
                    hex(&a.digest),
                )
            })
            .collect()
    }

    #[test]
    fn the_mapping_matches_the_hand_laid_example() {
        assert_eq!(logic::TABLE_BYTES, 512);
        assert_eq!(logic::MANIFEST_MODULE, "/install/manifest");
        assert_eq!(format!("/{MODULE_REL}"), logic::MANIFEST_MODULE);
        let medium = medium();
        assert_eq!(listed(&medium.artifacts().unwrap()), expected());

        // The installer's own order, before sorting: the table, the parts
        // in table order, the deployment, the pinned files.
        let parts = bundle::installer_manifest(&medium.bundle).unwrap();
        let deployment: Vec<(&str, &[u8])> = medium
            .deployment
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let pinned: Vec<(&str, &[u8])> = medium
            .pinned
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let items = logic::items(&medium.bundle, &parts, &deployment, &pinned).unwrap();
        let got: Vec<(u8, &str, &[u8])> = items
            .iter()
            .map(|i| (i.kind as u8, std::str::from_utf8(i.name).unwrap(), i.bytes))
            .collect();
        let want: Vec<(u8, &str, &[u8])> = vec![
            (1, "install.table", &medium.bundle[..512]),
            (1, "esp.512", b"e51"),
            (1, "esp.4096", b"e409"),
            (1, "slots.512", b"s512_"),
            (1, "slots.4096", b"s4096_"),
            (3, "seed", b"seed___"),
            (2, "kernel", b"KERNEL"),
            (4, "neo-init", b"init"),
            (4, "neo-worker", b"worker"),
            (4, "neo-shell", b"shell"),
            (4, "neo-arthur", b"arthur"),
            (5, "m.neom", b"model"),
            (5, "m.vocb", b"vocab"),
        ];
        assert_eq!(got, want);

        // A bundle shorter than its table, and a part the manifest has no
        // name for.
        assert_eq!(
            logic::items(&medium.bundle[..511], &parts, &[], &[]).unwrap_err(),
            logic::ListError::ShortBundle
        );
        let mut unknown = parts.clone();
        unknown[0].name = "esp-1024".to_string();
        assert_eq!(
            logic::items(&medium.bundle, &unknown, &[], &[]).unwrap_err(),
            logic::ListError::Part
        );
        let mut outside = parts.clone();
        outside[4].length += 1;
        assert_eq!(
            logic::items(&medium.bundle, &outside, &[], &[]).unwrap_err(),
            logic::ListError::Part
        );
    }

    fn anchor() -> Vec<u8> {
        fs::read(test_anchor_path()).expect("the test anchor")
    }

    #[test]
    fn the_built_manifest_is_admitted_and_says_what_the_example_says() {
        let (anchor, medium) = (anchor(), medium());
        let object = build(&anchor, &medium, Variant::Valid).unwrap();
        // Deterministic.
        assert_eq!(object, build(&anchor, &medium, Variant::Valid).unwrap());
        check_staged(&anchor, &object, &medium).unwrap();

        let envelope = Envelope::decode(&object).unwrap();
        let manifest = ReleaseManifest::decode(envelope.body).unwrap();
        assert_eq!(listed(&manifest.artifacts), expected());
        assert_eq!(manifest.sequence, 1);
        assert_eq!(manifest.min_installed_sequence, 0);
        assert_eq!(manifest.kernel_root_version, 1);
        assert_eq!(manifest.policy_epoch, 1);
        assert_eq!(manifest.release_key_version, 1);
        assert_eq!(&manifest.product, b"logansos\0\0\0\0\0\0\0\0");
        assert_eq!(&manifest.platform, b"x86_64-uefi\0\0\0\0\0");
        assert_eq!(manifest.expires, 0);
    }

    #[test]
    fn a_manifest_that_does_not_match_or_verify_is_refused() {
        let (anchor, medium) = (anchor(), medium());
        let object = build(&anchor, &medium, Variant::Valid).unwrap();

        // One byte of any file changed.
        for change in 0..3 {
            let mut other = medium.clone();
            match change {
                0 => other.bundle[600 - 80] ^= 1,
                1 => other.deployment[0].1[0] ^= 1,
                _ => other.pinned[1].1[0] ^= 1,
            }
            let refused = check_staged(&anchor, &object, &other).unwrap_err();
            assert!(refused.contains("does not match the medium"), "{refused}");
        }
        // A file the manifest does not name, and one it names that is gone.
        let mut more = medium.clone();
        more.pinned.push(("extra.neom".to_string(), b"x".to_vec()));
        assert!(
            check_staged(&anchor, &object, &more)
                .unwrap_err()
                .contains("NotInManifest")
        );
        let mut fewer = medium.clone();
        fewer.pinned.pop();
        assert!(
            check_staged(&anchor, &object, &fewer)
                .unwrap_err()
                .contains("NotPresent")
        );
        // A damaged signature.
        let mut damaged = object.clone();
        *damaged.last_mut().unwrap() ^= 1;
        assert!(
            check_staged(&anchor, &damaged, &medium)
                .unwrap_err()
                .contains("BadSignature")
        );

        // Each test variant, for its own reason.
        for (variant, why) in [
            (Variant::WrongRoot, "UntrustedReleaseKey"),
            (Variant::WrongPlatform, "WrongDevice"),
            (Variant::Omits, "NotInManifest"),
            (Variant::Extra, "NotPresent"),
        ] {
            let object = build(&anchor, &medium, variant).unwrap();
            let refused = check_staged(&anchor, &object, &medium).unwrap_err();
            assert!(refused.contains(why), "{variant:?}: {refused}");
        }
        // The pack is those four, in that order.
        let pack = test_pack(&anchor, &medium).unwrap();
        assert_eq!(u32::from_le_bytes(pack[..4].try_into().unwrap()), 4);
        let first = u32::from_le_bytes(pack[4..8].try_into().unwrap()) as usize;
        assert_eq!(
            &pack[8..8 + first],
            build(&anchor, &medium, Variant::WrongRoot).unwrap()
        );
    }

    #[test]
    fn the_product_build_refuses_the_test_root() {
        assert!(refuse_test_anchor_in_product(&anchor()).is_err());
        assert!(refuse_test_anchor_in_product(b"another root").is_ok());
    }
}
