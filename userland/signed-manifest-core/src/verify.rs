// SPDX-License-Identifier: MPL-2.0
//! Verification: the root chain, a release manifest, and its artifacts.
//!
//! Nothing here has an "accept unsigned" path, and a caller only ever holds
//! a [`TrustedRoot`] or a [`VerifiedRelease`] that passed every check.

use pq_core::mldsa87::{STACK_BYTES_VERIFY, StackBounds};
use sha2::{Digest, Sha512};

use crate::Error;
use crate::envelope::{Envelope, Role};
use crate::keys::PublicPair;
use crate::release::{Artifact, ArtifactKind, LABEL_LEN, ReleaseManifest};
use crate::root::RootMetadata;

/// Check both signatures of `envelope` against `pair`, for `role`.
///
/// Both are always checked, with the key identifiers, and the result is one
/// yes or no: a caller can't learn which signature failed.
fn check_signatures(
    envelope: &Envelope<'_>,
    role: Role,
    pair: &PublicPair,
    stack: StackBounds,
) -> Result<(), Error> {
    // Too little stack is its own answer: it must never look like a
    // signature that failed.
    require_stack(stack)?;
    if envelope.role != role {
        return Err(Error::WrongRole);
    }
    let ids_match = (envelope.ed25519_key_id == pair.ed25519_id())
        & (envelope.mldsa87_key_id == pair.mldsa87_id());
    let message = envelope.signed_message();

    let ed25519_ok = match ed25519_dalek::VerifyingKey::from_bytes(&pair.ed25519) {
        Ok(key) => {
            let signature = ed25519_dalek::Signature::from_bytes(&envelope.ed25519_signature);
            key.verify_strict(&message, &signature).is_ok()
        }
        Err(_) => false,
    };
    let mldsa87_ok = pq_core::mldsa87::verify(
        stack,
        pair.mldsa87.as_slice(),
        &message,
        role.mldsa_context(),
        envelope.mldsa87_signature,
    )
    .is_ok();

    if ids_match & ed25519_ok & mldsa87_ok {
        Ok(())
    } else {
        Err(Error::BadSignature)
    }
}

/// The stack a signature check needs, checked before anything is read. The
/// margin covers this crate's own frames above the ML-DSA-87 call.
fn require_stack(stack: StackBounds) -> Result<(), Error> {
    if stack.remaining() >= STACK_BYTES_VERIFY + STACK_MARGIN {
        Ok(())
    } else {
        Err(Error::StackTooSmall)
    }
}

/// What this crate's own frames may use between its entry points and the
/// ML-DSA-87 verification.
const STACK_MARGIN: usize = 16 * 1024;

/// The stack a thread needs to call the verifying functions in this module.
pub const STACK_BYTES: usize = STACK_BYTES_VERIFY + 2 * STACK_MARGIN;

/// Root metadata this device trusts. It can only be made by [`anchor`] or by
/// advancing an existing one with a verified rotation.
///
/// [`anchor`]: TrustedRoot::anchor
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrustedRoot(RootMetadata);

impl TrustedRoot {
    /// The first root a device trusts.
    ///
    /// `object` is one root metadata envelope, signed by the root pair it
    /// names. That signature only shows the object is intact and that its
    /// maker held both private keys: **the trust comes from where the bytes
    /// came from.** Call this only with bytes taken from the verified image
    /// itself (compiled in, or from a volume already admitted), never with
    /// bytes from the network or from an update.
    pub fn anchor(object: &[u8], stack: StackBounds) -> Result<Self, Error> {
        require_stack(stack)?;
        let envelope = Envelope::decode(object)?;
        if envelope.role != Role::Root {
            return Err(Error::WrongRole);
        }
        let metadata = RootMetadata::decode(envelope.body)?;
        check_signatures(&envelope, Role::Root, &metadata.root, stack)?;
        Ok(Self(metadata))
    }

    /// Move to the next root version.
    ///
    /// `rotation` is two envelopes over the same body: the first signed by
    /// the root pair the new metadata names, the second by this root's pair.
    /// So a rotation needs both algorithms under the old root and under the
    /// new one. The new version must be exactly this one plus one, and no
    /// counter may go down.
    pub fn advance(&self, rotation: &[u8], stack: StackBounds) -> Result<Self, Error> {
        require_stack(stack)?;
        let (by_new, rest) = Envelope::decode_prefix(rotation)?;
        let by_old = Envelope::decode(rest)?;
        if by_new.role != Role::Root || by_old.role != Role::Root {
            return Err(Error::WrongRole);
        }
        if by_new.body != by_old.body {
            return Err(Error::Malformed);
        }
        let next = RootMetadata::decode(by_new.body)?;

        // Both pairs are checked before any rule is reported, so an
        // unauthenticated object can't be used to probe the rules.
        let new_ok = check_signatures(&by_new, Role::Root, &next.root, stack);
        let old_ok = check_signatures(&by_old, Role::Root, &self.0.root, stack);
        new_ok.and(old_ok)?;

        let current = &self.0;
        let key_changed = next.release != current.release;
        let version_raised = next.release_key_version > current.release_key_version;
        if current.root_version.checked_add(1) != Some(next.root_version)
            || next.policy_epoch < current.policy_epoch
            || next.release_key_version < current.release_key_version
            || next.min_release_key_version < current.min_release_key_version
            // A different release pair is a new key version, and a new key
            // version is a different pair.
            || key_changed != version_raised
        {
            return Err(Error::RootChain);
        }
        Ok(Self(next))
    }

    /// Apply each rotation in order. Any failure leaves nothing changed.
    pub fn advance_all(&self, rotations: &[&[u8]], stack: StackBounds) -> Result<Self, Error> {
        let mut root = self.clone();
        for rotation in rotations {
            root = root.advance(rotation, stack)?;
        }
        Ok(root)
    }

    pub fn metadata(&self) -> &RootMetadata {
        &self.0
    }
}

/// What the verifier needs to know about the device it runs on.
#[derive(Clone, Copy, Debug)]
pub struct Device<'a> {
    pub product: &'a [u8; LABEL_LEN],
    pub platform: &'a [u8; LABEL_LEN],
    /// The release key version the device has committed to (the trust
    /// record's [`Record::release_key_version`]); 0 if nothing is installed.
    ///
    /// [`Record::release_key_version`]: crate::trust::Record::release_key_version
    pub installed_release_key_version: u32,
    /// The highest sequence marked good under that key version (the trust
    /// record's `good_sequence`); 0 if nothing is installed. Sequences are
    /// numbered within a release key version: this is never compared with a
    /// release under another one.
    pub installed_sequence: u64,
    /// The policy epoch the device has reached. Never lowered.
    pub policy_epoch: u32,
}

/// A release manifest that passed every check in [`verify_release`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedRelease(ReleaseManifest);

/// Verify a release manifest for this device.
///
/// `now` is the time in seconds since the Unix epoch, or `None` where no
/// trustworthy clock exists yet (early boot): then expiry is not checked,
/// and the caller should say so wherever it reports the result.
pub fn verify_release(
    root: &TrustedRoot,
    object: &[u8],
    device: &Device<'_>,
    now: Option<u64>,
    stack: StackBounds,
) -> Result<VerifiedRelease, Error> {
    require_stack(stack)?;
    let envelope = Envelope::decode(object)?;
    if envelope.role != Role::Release {
        return Err(Error::WrongRole);
    }
    let manifest = ReleaseManifest::decode(envelope.body)?;
    let trusted = root.metadata();

    // Signed by the pair this root authorises, at a key version it accepts.
    if manifest.release_pair_id != trusted.release.pair_id()
        || manifest.release_key_version != trusted.release_key_version
        || manifest.release_key_version < trusted.min_release_key_version
    {
        return Err(Error::UntrustedReleaseKey);
    }
    check_signatures(&envelope, Role::Release, &trusted.release, stack)?;

    // From here on the manifest is authentic; these are policy.
    // The policy epoch is the root's to set: a manifest's must equal the
    // epoch of the root it is verified under, so the release signer cannot
    // raise it. The root's is never below what the device has reached.
    if manifest.policy_epoch != trusted.policy_epoch || trusted.policy_epoch < device.policy_epoch {
        return Err(Error::PolicyEpoch);
    }
    // The kernel's compiled anchor can't be a root this one hasn't reached.
    // (Whether it is on the device's own chain, and not below its base, is
    // the admission decision's check: this verifier holds one root, not a
    // chain.)
    if manifest.kernel_root_version > trusted.root_version {
        return Err(Error::KernelRoot);
    }
    // Sequences are ordered within a release key version, and the key
    // version here is authenticated: the root names it and the pair that
    // signed. Ordering is (release key version, sequence).
    if manifest.release_key_version < device.installed_release_key_version {
        return Err(Error::Rollback);
    }
    if manifest.release_key_version == device.installed_release_key_version {
        if manifest.sequence <= device.installed_sequence {
            return Err(Error::Rollback);
        }
        if device.installed_sequence < manifest.min_installed_sequence {
            return Err(Error::TooOldToUpgrade);
        }
    } else if manifest.min_installed_sequence != 0 {
        // The first release under a new key version starts a new numbering
        // (any sequence from 1; zero is malformed). It cannot name a
        // release it must be applied over: the installed sequence is in
        // the old numbering.
        return Err(Error::TooOldToUpgrade);
    }
    if &manifest.product != device.product || &manifest.platform != device.platform {
        return Err(Error::WrongDevice);
    }
    if let Some(now) = now
        && manifest.expires != 0
        && now > manifest.expires
    {
        return Err(Error::Expired);
    }
    Ok(VerifiedRelease(manifest))
}

/// What the boot check needs to know about the device and the running
/// kernel. **No sequence and no clock:** an installed release that is older
/// than another, or has aged, must still boot (plan 4.3).
#[derive(Clone, Copy, Debug)]
pub struct Boot<'a> {
    pub product: &'a [u8; LABEL_LEN],
    pub platform: &'a [u8; LABEL_LEN],
    /// The epoch floor: the record's, or 0 when there is no record.
    pub policy_epoch_floor: u32,
    /// The SHA-512 the record holds for this slot's manifest.
    pub manifest_sha512: &'a [u8; 64],
    /// The running kernel's compiled anchor version.
    pub anchor_version: u32,
}

/// A manifest that passed [`verify_bootable`]. A separate type from
/// [`VerifiedRelease`]: a boot check never stands in for admission.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BootableRelease {
    manifest: ReleaseManifest,
    object_sha512: [u8; 64],
}

/// May this slot, admitted earlier, still run?
///
/// `object` is the manifest object as read from the slot. In order:
/// 1. its SHA-512 is the one the record holds, before anything else, the
///    stack check included: a
///    different, validly signed manifest is refused here;
/// 2. the release key is the root's, and both signatures verify;
/// 3. the manifest's epoch is the root's, and the root's is not below the
///    floor;
/// 4. the product and the platform are this device's;
/// 5. the release's kernel root version is the running kernel's compiled
///    anchor version.
///
/// It does not compare the sequence, `min_installed_sequence` or the
/// expiry, and has no parameter through which they could be asked for.
pub fn verify_bootable(
    root: &TrustedRoot,
    object: &[u8],
    boot: &Boot<'_>,
    stack: StackBounds,
) -> Result<BootableRelease, Error> {
    // The hash comes before everything, the stack check included: an
    // object that is not the admitted one is named as that, whatever else
    // is wrong.
    let object_sha512: [u8; 64] = Sha512::digest(object).into();
    if &object_sha512 != boot.manifest_sha512 {
        return Err(Error::NotTheAdmittedManifest);
    }
    require_stack(stack)?;
    let envelope = Envelope::decode(object)?;
    if envelope.role != Role::Release {
        return Err(Error::WrongRole);
    }
    let manifest = ReleaseManifest::decode(envelope.body)?;
    let trusted = root.metadata();

    if manifest.release_pair_id != trusted.release.pair_id()
        || manifest.release_key_version != trusted.release_key_version
        || manifest.release_key_version < trusted.min_release_key_version
    {
        return Err(Error::UntrustedReleaseKey);
    }
    check_signatures(&envelope, Role::Release, &trusted.release, stack)?;

    if manifest.policy_epoch != trusted.policy_epoch
        || trusted.policy_epoch < boot.policy_epoch_floor
    {
        return Err(Error::PolicyEpoch);
    }
    if &manifest.product != boot.product || &manifest.platform != boot.platform {
        return Err(Error::WrongDevice);
    }
    if manifest.kernel_root_version != boot.anchor_version {
        return Err(Error::NotThisKernel);
    }
    Ok(BootableRelease {
        manifest,
        object_sha512,
    })
}

fn begin_check<'a>(
    manifest: &'a ReleaseManifest,
    kind: ArtifactKind,
    name: &[u8],
) -> Result<ArtifactCheck<'a>, Error> {
    let artifact = manifest
        .artifact(kind, name)
        .ok_or(Error::UnknownArtifact)?;
    Ok(ArtifactCheck {
        artifact,
        hash: Sha512::new(),
        seen: 0,
    })
}

impl BootableRelease {
    pub fn manifest(&self) -> &ReleaseManifest {
        &self.manifest
    }

    /// The SHA-512 of the object that was checked.
    pub fn object_sha512(&self) -> &[u8; 64] {
        &self.object_sha512
    }

    /// Start checking one artifact as the kernel reads it to use it.
    pub fn begin(&self, kind: ArtifactKind, name: &[u8]) -> Result<ArtifactCheck<'_>, Error> {
        begin_check(&self.manifest, kind, name)
    }

    pub fn check_artifact(
        &self,
        kind: ArtifactKind,
        name: &[u8],
        bytes: &[u8],
    ) -> Result<(), Error> {
        let mut check = self.begin(kind, name)?;
        check.update(bytes)?;
        check.finish()
    }
}

impl VerifiedRelease {
    pub fn manifest(&self) -> &ReleaseManifest {
        &self.0
    }

    /// Start checking one artifact's bytes as they arrive.
    pub fn begin(&self, kind: ArtifactKind, name: &[u8]) -> Result<ArtifactCheck<'_>, Error> {
        let artifact = self.0.artifact(kind, name).ok_or(Error::UnknownArtifact)?;
        Ok(ArtifactCheck {
            artifact,
            hash: Sha512::new(),
            seen: 0,
        })
    }

    /// Check an artifact that is all in memory.
    pub fn check_artifact(
        &self,
        kind: ArtifactKind,
        name: &[u8],
        bytes: &[u8],
    ) -> Result<(), Error> {
        let mut check = self.begin(kind, name)?;
        check.update(bytes)?;
        check.finish()
    }
}

/// An artifact being checked against its manifest entry.
pub struct ArtifactCheck<'a> {
    artifact: &'a Artifact,
    hash: Sha512,
    seen: u64,
}

impl ArtifactCheck<'_> {
    /// Feed the next bytes. Fails as soon as more bytes arrive than the
    /// manifest says the artifact has.
    pub fn update(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.seen = self
            .seen
            .checked_add(bytes.len() as u64)
            .ok_or(Error::ArtifactMismatch)?;
        if self.seen > self.artifact.length {
            return Err(Error::ArtifactMismatch);
        }
        self.hash.update(bytes);
        Ok(())
    }

    /// The artifact is complete: its length and digest must be the
    /// manifest's.
    pub fn finish(self) -> Result<(), Error> {
        if self.seen == self.artifact.length
            && self.hash.finalize().as_slice() == self.artifact.digest
        {
            Ok(())
        } else {
            Err(Error::ArtifactMismatch)
        }
    }
}
