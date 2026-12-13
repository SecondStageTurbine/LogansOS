// SPDX-License-Identifier: MPL-2.0
//! Fresh-install admission (OT-129 rung 2b.3): may this signed release be
//! installed on a disk that holds nothing of ours, and is everything about
//! to be installed exactly what the release names?
//!
//! Two pure functions
//! (`docs/THINK-2026-12-13-ot129-2b3-install-admission.md`, 3.2 and 3.3):
//!
//! - [`admit_fresh`] (or [`TrustedRoot::anchor`] then
//!   [`admit_fresh_under`], so a kernel can run the two signature checks
//!   as separate steps): the release verifies under the compiled anchor,
//!   was built against exactly that anchor, and names nothing it must be
//!   applied over. It returns the first trust record.
//! - [`check_inventory`]: every item to be installed is in the manifest
//!   with its length and SHA-512, and every artifact in the manifest is one
//!   of the items.
//!
//! Neither can tell whether a disk is fresh. That is the installer's own
//! classification, and nothing here may stand in for it.

use alloc::vec::Vec;

use pq_core::mldsa87::StackBounds;

use crate::Error;
use crate::admit::{AnchorRefusal, Refused, manifest_sha512};
use crate::release::{ArtifactKind, LABEL_LEN};
use crate::trust::{Record, SlotId};
use crate::verify::{Device, TrustedRoot, VerifiedRelease, verify_release};

/// A fresh install's inputs.
#[derive(Clone, Copy, Debug)]
pub struct Fresh<'a> {
    /// The installing kernel's compiled anchor: a root metadata object.
    pub anchor: &'a [u8],
    /// The signed release manifest object.
    pub manifest: &'a [u8],
    pub product: &'a [u8; LABEL_LEN],
    pub platform: &'a [u8; LABEL_LEN],
    /// The time, only when the clock is confirmed.
    pub now: Option<u64>,
}

/// An admitted fresh install.
#[derive(Clone, Debug)]
pub struct FreshAdmission {
    /// The verified manifest, for [`check_inventory`].
    pub release: VerifiedRelease,
    /// The first trust record: slot A good, the anchor as the base, the
    /// manifest's sequence as the floor, the root's epoch.
    pub record: Record,
}

/// May this release be installed fresh? Both signature checks in one call.
pub fn admit_fresh(fresh: &Fresh<'_>, stack: StackBounds) -> Result<FreshAdmission, Refused> {
    let root = TrustedRoot::anchor(fresh.anchor, stack).map_err(Refused::Object)?;
    admit_fresh_under(&root, fresh, stack)
}

/// The same, given the anchor already verified as `root` by
/// [`TrustedRoot::anchor`] on `fresh.anchor`.
///
/// In order:
/// 1. the manifest verifies under the anchor's root: both signatures, the
///    release key the root names, the manifest's epoch equal to the
///    root's, the product and platform, the expiry when the time is known.
///    There is nothing installed, so the sequence floor is zero and a
///    manifest that names a release it must be applied over
///    (`min_installed_sequence` above zero) is refused;
/// 2. the manifest's kernel root version **equals** the anchor's version:
///    a release built against another root is not this installer's;
/// 3. the first record is built from the anchor object and the manifest.
///    If `root` is not the root that object holds, that is refused.
pub fn admit_fresh_under(
    root: &TrustedRoot,
    fresh: &Fresh<'_>,
    stack: StackBounds,
) -> Result<FreshAdmission, Refused> {
    let trusted = root.metadata();
    let device = Device {
        product: fresh.product,
        platform: fresh.platform,
        installed_release_key_version: trusted.release_key_version,
        installed_sequence: 0,
        policy_epoch: trusted.policy_epoch,
    };
    let release =
        verify_release(root, fresh.manifest, &device, fresh.now, stack).map_err(Refused::Object)?;
    let manifest = release.manifest();
    if manifest.kernel_root_version != trusted.root_version {
        return Err(Refused::Object(Error::NotThisKernel));
    }
    let record = Record::first(
        fresh.anchor,
        SlotId::A,
        manifest.sequence,
        manifest_sha512(fresh.manifest),
        manifest.policy_epoch,
    )
    .map_err(Refused::Record)?;
    // The record's base is the object's own root; it must be the root the
    // signatures were checked under.
    if record.base_version() != trusted.root_version
        || record.release_key_version() != trusted.release_key_version
        || record.policy_epoch() != trusted.policy_epoch
    {
        return Err(Refused::Anchor(AnchorRefusal::Fork));
    }
    Ok(FreshAdmission { release, record })
}

/// One thing the installer is about to install.
#[derive(Clone, Copy, Debug)]
pub struct Item<'a> {
    pub kind: ArtifactKind,
    pub name: &'a [u8],
    pub bytes: &'a [u8],
}

/// Why the inventory does not match the manifest. `index` is the item's
/// place in the list given.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InventoryError {
    /// The manifest has no artifact with this item's kind and name.
    NotInManifest { index: usize },
    /// The item's length or SHA-512 is not the manifest's.
    Mismatch { index: usize },
    /// Two items have the same kind and name.
    Duplicate { index: usize },
    /// The manifest names an artifact that is not among the items: `index`
    /// is its place in the manifest's list.
    NotPresent { index: usize },
}

/// Is what will be installed exactly what the release names?
///
/// Both directions: every item is an artifact of the manifest with the
/// right length and SHA-512, no two items are the same artifact, and every
/// artifact of the manifest is one of the items. Nothing else may be
/// installed, and nothing named may be left out.
///
/// The names are settled before anything is hashed, so a list that does
/// not match is refused without reading a file; then the items are hashed
/// smallest first, so one altered small file is found without hashing the
/// large ones. When several things are wrong, the first found in that
/// order is the one reported.
// Not inlined: `cargo xtask stack-depth` bounds the hashing's call chain
// from this symbol in every code generation.
#[inline(never)]
pub fn check_inventory(
    release: &VerifiedRelease,
    items: &[Item<'_>],
) -> Result<(), InventoryError> {
    let manifest = release.manifest();
    for (index, item) in items.iter().enumerate() {
        if items[..index]
            .iter()
            .any(|earlier| earlier.kind == item.kind && earlier.name == item.name)
        {
            return Err(InventoryError::Duplicate { index });
        }
        if manifest.artifact(item.kind, item.name).is_none() {
            return Err(InventoryError::NotInManifest { index });
        }
    }
    for (index, artifact) in manifest.artifacts.iter().enumerate() {
        if !items
            .iter()
            .any(|item| item.kind == artifact.kind && item.name == artifact.name.as_slice())
        {
            return Err(InventoryError::NotPresent { index });
        }
    }
    // Smallest first, equal lengths in the caller's order. An insertion
    // sort by hand: there are at most `MAX_ARTIFACTS` items by now, and the
    // library's sorts recurse, which would leave this function's call chain
    // without a bound (`cargo xtask stack-depth`).
    let mut order: Vec<usize> = (0..items.len()).collect();
    for sorted in 1..order.len() {
        let mut at = sorted;
        while at > 0 && items[order[at - 1]].bytes.len() > items[order[at]].bytes.len() {
            order.swap(at - 1, at);
            at -= 1;
        }
    }
    for index in order {
        let item = &items[index];
        match release.check_artifact(item.kind, item.name, item.bytes) {
            Ok(()) => {}
            // The name was found above; anything else is the content.
            Err(_) => return Err(InventoryError::Mismatch { index }),
        }
    }
    Ok(())
}
