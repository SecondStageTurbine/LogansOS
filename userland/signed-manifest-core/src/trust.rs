// SPDX-License-Identifier: MPL-2.0
//! `NEOTRUST1`, the device's anti-rollback record (OT-129 rung 2b.1).
//!
//! The rules are section 4 of
//! `docs/THINK-2026-12-06-ot129-2b-signed-admission.md`; the byte layout and
//! its worked example are `docs/THINK-2026-12-07-ot129-2b1-trust-record.md`.
//! This module is the record's format and its state changes, and nothing
//! else: **it checks no signature.** The root chain it carries is re-verified
//! from the kernel's compiled anchor at every boot, by
//! [`TrustedRoot::advance_all`](crate::verify::TrustedRoot::advance_all).
//! Here the chain is only read for its layout and its version numbers.
//!
//! A [`Record`] can be made in three ways: [`Record::first`], [`Record::decode`]
//! or a state change of an existing one. All three end in the same rule check,
//! so every `Record` value satisfies every rule in [`Record::check`],
//! including the base rule's invariant: no slot that is not empty has an
//! anchor version below the base's.
//!
//! ```text
//! offset  len  field
//!      0   10  magic "NEOTRUST1\0"
//!     10    2  format version, 1
//!     12    4  zero
//!     16    8  generation, from 1; the newer of the two copies has the higher
//!     24    8  good_sequence: the highest release sequence marked good
//!              under the committed release key version (the chain tip's)
//!     32    4  policy_epoch floor
//!     36    1  slot count, 2
//!     37    1  c: rotations on the chain, above the base
//!     38    1  p: pending rotations (c + p <= 8)
//!     39    1  zero
//!     40   88  slot A
//!    128   88  slot B
//!    216    R  the base: one root metadata object (R = 10,043)
//!      .  2R   each chain rotation, lowest version first
//!      .  2R   each pending rotation, lowest version first
//!      .   64  SHA-512 of every byte before it
//!
//! a slot:
//!      0    1  state: 0 empty, 1 placing, 2 placed, 3 trial, 4 good
//!      1    3  zero
//!      4    4  anchor version: the root version the slot's kernel was built
//!              against. Zero only when the slot is empty.
//!      8    4  the root version the release was admitted under
//!     12    4  zero
//!     16    8  release sequence
//!     24   64  SHA-512 of the slot's signed manifest object
//! ```
//!
//! Integers are little-endian. An empty slot is all zeros. A `placing` slot
//! has its state and its anchor version and is otherwise zero. A slot with a
//! release has no zero version, sequence or hash. Every record has exactly
//! one encoding.

use alloc::vec::Vec;

use sha2::{Digest, Sha512};

use crate::envelope::{Envelope, HEADER_LEN as ENVELOPE_HEADER_LEN, Role, SIGNATURES_LEN};
use crate::root::{ROOT_BODY_LEN, RootMetadata};
use crate::wire::{Reader, put_u16, put_u32, put_u64};

pub const MAGIC: [u8; 10] = *b"NEOTRUST1\0";
pub const FORMAT_VERSION: u16 = 1;
pub const SLOT_COUNT: usize = 2;
/// The most rotations a record holds above its base, chain and pending
/// together. A boot re-verifies at most twice this many signature pairs.
pub const MAX_ROTATIONS: usize = 8;

/// One root metadata object: an envelope around a root body.
pub const ROOT_OBJECT_LEN: usize = ENVELOPE_HEADER_LEN + ROOT_BODY_LEN + SIGNATURES_LEN;
/// A rotation object: the new root's body signed by the new root pair, then
/// by the old one.
pub const ROTATION_LEN: usize = 2 * ROOT_OBJECT_LEN;

pub const HEADER_LEN: usize = 40;
pub const SLOT_LEN: usize = 88;
pub const CHECKSUM_LEN: usize = 64;
pub const MANIFEST_HASH_LEN: usize = 64;
/// The base's offset in a record.
pub const BASE_OFFSET: usize = HEADER_LEN + SLOT_COUNT * SLOT_LEN;
/// A record with no rotations.
pub const MIN_LEN: usize = BASE_OFFSET + ROOT_OBJECT_LEN + CHECKSUM_LEN;
/// A record with [`MAX_ROTATIONS`] rotations: what a store must hold, twice.
pub const MAX_LEN: usize = MIN_LEN + MAX_ROTATIONS * ROTATION_LEN;

/// Why a record was not read, or a state change not made. One value per
/// rule.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    /// Not a `NEOTRUST1` record: the magic, a length, a reserved byte, a
    /// state, a count, or a root object's layout.
    Malformed,
    /// A format version this code does not know. Never read as version 1.
    Unsupported,
    /// The checksum does not match: a copy that was being written when the
    /// power went.
    Torn,
    /// The bytes decode but break one of the record's rules
    /// ([`Record::check`]). Never produced by a state change of a valid
    /// record.
    Inconsistent,
    /// The slot is not in the state this change starts from.
    SlotState,
    /// `placing` would overwrite a slot while no other slot is good.
    NoGoodSlot,
    /// The incoming release's kernel was built against a root below the
    /// base: a root this device has retired.
    AnchorBelowBase,
    /// `placed` names another anchor version than `placing` recorded.
    AnchorChanged,
    /// The release names a root version that the chain and the pending
    /// rotations do not reach, or an anchor above the root it was admitted
    /// under.
    RootNotReached,
    /// The release's sequence is not above `good_sequence` under the
    /// committed release key version, or the release was admitted under a
    /// release key version below the committed one.
    Rollback,
    /// The policy epoch offered is not the root's own.
    PolicyEpoch,
    /// A rotation offered without a release. A rotation is accepted only
    /// together with a release admitted under the root it leads to
    /// ([`Record::placed`]); alone it is refused and the device stays as
    /// it was.
    RotationWithoutRelease,
    /// A manifest hash of all zeros: not the hash of any object.
    ManifestHash,
    /// A ninth rotation above the base. `holder` is the slot whose anchor
    /// keeps the base where it is.
    TooManyRotations { holder: SlotId },
    /// The generation counter is at its maximum.
    Exhausted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SlotId {
    A,
    B,
}

impl SlotId {
    pub const ALL: [SlotId; SLOT_COUNT] = [SlotId::A, SlotId::B];

    pub const fn index(self) -> usize {
        match self {
            SlotId::A => 0,
            SlotId::B => 1,
        }
    }

    pub const fn other(self) -> SlotId {
        match self {
            SlotId::A => SlotId::B,
            SlotId::B => SlotId::A,
        }
    }
}

/// The states of a slot that holds a whole, checked release.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveState {
    /// Written and read back; not yet chosen to boot.
    Placed,
    /// Chosen to boot; not yet reported good.
    Trial,
    /// Booted and reported good.
    Good,
}

/// What the record holds about the release in a slot. Every value comes
/// from the signed manifest that admission verified.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Admitted {
    /// The manifest's `kernel_root_version`.
    pub anchor_version: u32,
    /// The version of the root the manifest was verified under.
    pub root_version: u32,
    pub sequence: u64,
    /// SHA-512 of the signed manifest object, as kept in the slot.
    pub manifest_sha512: [u8; MANIFEST_HASH_LEN],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Slot {
    Empty,
    /// Being written. Never bootable. Only the incoming release's anchor
    /// version is recorded.
    Placing {
        anchor_version: u32,
    },
    Live {
        state: LiveState,
        release: Admitted,
    },
}

impl Slot {
    /// The anchor version, for every slot that is not empty.
    pub const fn anchor_version(&self) -> Option<u32> {
        match self {
            Slot::Empty => None,
            Slot::Placing { anchor_version } => Some(*anchor_version),
            Slot::Live { release, .. } => Some(release.anchor_version),
        }
    }

    pub const fn is_good(&self) -> bool {
        matches!(
            self,
            Slot::Live {
                state: LiveState::Good,
                ..
            }
        )
    }
}

/// The record. See the module text for what holds of every value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Record {
    generation: u64,
    good_sequence: u64,
    policy_epoch: u32,
    slots: [Slot; SLOT_COUNT],
    base: Vec<u8>,
    chain: Vec<Vec<u8>>,
    pending: Vec<Vec<u8>>,
}

/// The version numbers of a record's roots, read from their layout.
struct Versions {
    base: u32,
    /// The highest root on the chain (the base's, with no rotations).
    chain_tip: u32,
    /// The chain tip's own policy epoch.
    chain_tip_epoch: u32,
    /// The highest root the pending rotations reach.
    pending_tip: u32,
    /// The release key version each stored root names, the base's first.
    key_versions: [u32; MAX_ROTATIONS + 1],
}

impl Versions {
    /// The release key version of the stored root with this version.
    fn key_version(&self, root_version: u32) -> Option<u32> {
        let index = root_version.checked_sub(self.base)? as usize;
        (root_version <= self.pending_tip).then(|| self.key_versions[index])
    }

    /// The committed release key version: the chain tip's.
    fn committed_key(&self) -> u32 {
        self.key_versions[(self.chain_tip - self.base) as usize]
    }

    /// The release key version the pending rotations reach.
    fn pending_key(&self) -> u32 {
        self.key_versions[(self.pending_tip - self.base) as usize]
    }
}

/// The metadata a root object carries. Layout only.
fn root_of(object: &[u8]) -> Result<RootMetadata, Refusal> {
    let envelope = Envelope::decode(object).map_err(|_| Refusal::Malformed)?;
    if envelope.role != Role::Root {
        return Err(Refusal::Malformed);
    }
    RootMetadata::decode(envelope.body).map_err(|_| Refusal::Malformed)
}

/// The metadata a rotation object carries. Layout only: two root envelopes
/// over one body.
fn rotation_of(rotation: &[u8]) -> Result<RootMetadata, Refusal> {
    if rotation.len() != ROTATION_LEN {
        return Err(Refusal::Malformed);
    }
    let (by_new, by_old) = rotation.split_at(ROOT_OBJECT_LEN);
    let new = Envelope::decode(by_new).map_err(|_| Refusal::Malformed)?;
    let old = Envelope::decode(by_old).map_err(|_| Refusal::Malformed)?;
    if new.role != Role::Root || old.role != Role::Root || new.body != old.body {
        return Err(Refusal::Malformed);
    }
    RootMetadata::decode(new.body).map_err(|_| Refusal::Malformed)
}

impl Record {
    /// The first record of a fresh install: one slot, good, and the base is
    /// the root the installed kernel was built against.
    ///
    /// `root_object` is that root's metadata object. The slot's anchor
    /// version and the root it was admitted under are both that root's
    /// version: an installer has one root and no rotations.
    pub fn first(
        root_object: &[u8],
        slot: SlotId,
        sequence: u64,
        manifest_sha512: [u8; MANIFEST_HASH_LEN],
        policy_epoch: u32,
    ) -> Result<Self, Refusal> {
        if root_object.len() != ROOT_OBJECT_LEN {
            return Err(Refusal::Malformed);
        }
        let root = root_of(root_object)?;
        if policy_epoch != root.policy_epoch {
            return Err(Refusal::PolicyEpoch);
        }
        if sequence == 0 {
            return Err(Refusal::Rollback);
        }
        if manifest_sha512 == [0; MANIFEST_HASH_LEN] {
            return Err(Refusal::ManifestHash);
        }
        let mut slots = [Slot::Empty; SLOT_COUNT];
        slots[slot.index()] = Slot::Live {
            state: LiveState::Good,
            release: Admitted {
                anchor_version: root.root_version,
                root_version: root.root_version,
                sequence,
                manifest_sha512,
            },
        };
        Self {
            generation: 1,
            good_sequence: sequence,
            policy_epoch,
            slots,
            base: root_object.to_vec(),
            chain: Vec::new(),
            pending: Vec::new(),
        }
        .checked()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn good_sequence(&self) -> u64 {
        self.good_sequence
    }

    pub fn policy_epoch(&self) -> u32 {
        self.policy_epoch
    }

    /// The committed release key version: the one the chain tip names, and
    /// the one `good_sequence` counts in. Read from the root's layout; the
    /// chain is authenticated at boot, not here.
    pub fn release_key_version(&self) -> u32 {
        // A `Record` value has passed `check`, which decoded every root.
        self.versions()
            .map_or(0, |versions| versions.committed_key())
    }

    pub fn slot(&self, slot: SlotId) -> &Slot {
        &self.slots[slot.index()]
    }

    /// The base: a root metadata object.
    pub fn base(&self) -> &[u8] {
        &self.base
    }

    /// The rotations above the base, lowest version first.
    pub fn chain(&self) -> impl ExactSizeIterator<Item = &[u8]> {
        self.chain.iter().map(Vec::as_slice)
    }

    /// The rotations that came with an update not yet marked good.
    pub fn pending(&self) -> impl ExactSizeIterator<Item = &[u8]> {
        self.pending.iter().map(Vec::as_slice)
    }

    /// The base's root version.
    pub fn base_version(&self) -> u32 {
        // A `Record` value has passed `check`, which decoded the base.
        root_of(&self.base).map_or(0, |root| root.root_version)
    }

    /// The slot whose anchor keeps the base where it is: the one with the
    /// lowest anchor version among the slots that are not empty.
    pub fn base_holder(&self) -> SlotId {
        let anchor = |slot: SlotId| self.slot(slot).anchor_version().unwrap_or(u32::MAX);
        if anchor(SlotId::B) < anchor(SlotId::A) {
            SlotId::B
        } else {
            SlotId::A
        }
    }

    fn versions(&self) -> Result<Versions, Refusal> {
        if self.base.len() != ROOT_OBJECT_LEN {
            return Err(Refusal::Malformed);
        }
        if self.chain.len() + self.pending.len() > MAX_ROTATIONS {
            return Err(Refusal::Inconsistent);
        }
        let base = root_of(&self.base)?;
        let mut tip = base.root_version;
        let mut chain_tip = tip;
        let mut chain_tip_epoch = base.policy_epoch;
        let mut tip_epoch = base.policy_epoch;
        let mut key_versions = [0; MAX_ROTATIONS + 1];
        key_versions[0] = base.release_key_version;
        for (index, rotation) in self.chain.iter().chain(&self.pending).enumerate() {
            let root = rotation_of(rotation)?;
            if tip.checked_add(1) != Some(root.root_version)
                || root.release_key_version < key_versions[index]
                || root.policy_epoch < tip_epoch
            {
                return Err(Refusal::Inconsistent);
            }
            key_versions[index + 1] = root.release_key_version;
            tip = root.root_version;
            tip_epoch = root.policy_epoch;
            if index < self.chain.len() {
                chain_tip = tip;
                chain_tip_epoch = root.policy_epoch;
            }
        }
        Ok(Versions {
            base: base.root_version,
            chain_tip,
            chain_tip_epoch,
            pending_tip: tip,
            key_versions,
        })
    }

    /// Every rule a record must satisfy by itself.
    ///
    /// 1. The generation is at least 1.
    /// 2. The chain and the pending rotations together are at most
    ///    [`MAX_ROTATIONS`].
    /// 3. The base is a root object, and each rotation is one version above
    ///    the root before it and names no lower release key version and no
    ///    lower policy epoch.
    /// 4. **No slot that is not empty has an anchor version below the
    ///    base's** (the base rule's invariant).
    /// 5. A slot with a release in it: its anchor is not above the root it
    ///    was admitted under; that root is on the chain if the slot is good,
    ///    and reached by the chain and the pending rotations otherwise; its
    ///    manifest hash is not all zeros; and its sequence is compared with
    ///    `good_sequence` only within its own release key version (the one
    ///    its admitted root names):
    ///    - a good slot under the committed key version has a sequence at
    ///      most `good_sequence`; a good slot under an earlier key version
    ///      is not compared (its numbering is another domain's);
    ///    - a slot that is not good is under the key version the pending
    ///      rotations reach. If that is the committed one its sequence is
    ///      above `good_sequence`; if it is higher, any sequence from 1.
    /// 6. At least one slot is good.
    /// 7. Pending rotations exist only while a slot is `placed` or `trial`.
    /// 8. The epoch floor is the chain tip's own policy epoch: the root
    ///    sets it, and nothing else does.
    ///
    /// Rules 1 to 5 and 8 are the plan's (section 4). Rules 6 and 7 are
    /// this rung's, accepted on 2026-12-07 and written into the plan
    /// then: rule 6 because `placing` is refused unless the other slot is
    /// good, rule 7 because a rotation is accepted only with a release.
    pub fn check(&self) -> Result<(), Refusal> {
        if self.generation == 0 || self.chain.len() + self.pending.len() > MAX_ROTATIONS {
            return Err(Refusal::Inconsistent);
        }
        let versions = self.versions()?;
        let mut candidate = false;
        for slot in &self.slots {
            if let Some(anchor) = slot.anchor_version()
                && (anchor == 0 || anchor < versions.base)
            {
                return Err(Refusal::Inconsistent);
            }
            let Slot::Live { state, release } = slot else {
                continue;
            };
            let good = *state == LiveState::Good;
            candidate |= !good;
            let reach = if good {
                versions.chain_tip
            } else {
                versions.pending_tip
            };
            if release.anchor_version > release.root_version
                || release.root_version > reach
                || release.sequence == 0
                || release.manifest_sha512 == [0; MANIFEST_HASH_LEN]
            {
                return Err(Refusal::Inconsistent);
            }
            let key = versions
                .key_version(release.root_version)
                .ok_or(Refusal::Inconsistent)?;
            let committed = versions.committed_key();
            let in_order = if good {
                key < committed || release.sequence <= self.good_sequence
            } else {
                key == versions.pending_key()
                    && (key > committed || release.sequence > self.good_sequence)
            };
            if !in_order {
                return Err(Refusal::Inconsistent);
            }
        }
        if !self.slots.iter().any(Slot::is_good)
            || (!self.pending.is_empty() && !candidate)
            || self.policy_epoch != versions.chain_tip_epoch
        {
            return Err(Refusal::Inconsistent);
        }
        Ok(())
    }

    fn checked(self) -> Result<Self, Refusal> {
        self.check()?;
        Ok(self)
    }

    /// A copy with the next generation, to change and then check.
    fn next(&self) -> Result<Self, Refusal> {
        let mut next = self.clone();
        next.generation = self.generation.checked_add(1).ok_or(Refusal::Exhausted)?;
        Ok(next)
    }

    /// Start writing a release into `slot`. **The one change in which the
    /// base may move.**
    ///
    /// `anchor_version` is the incoming release's, from the manifest
    /// admission has just verified. In one record:
    /// 1. the slot's whole entry is cleared, and so are the pending
    ///    rotations (they came with the release this one replaces);
    /// 2. the slot becomes `placing` with the incoming anchor version;
    /// 3. *m* is the lowest anchor version among all slots that are not
    ///    empty, this one included;
    /// 4. if *m* is above the base and a root with version *m* is on the
    ///    chain, that root becomes the base and every rotation at or below
    ///    it is dropped. Otherwise the base stays.
    pub fn placing(&self, slot: SlotId, anchor_version: u32) -> Result<Self, Refusal> {
        let versions = self.versions()?;
        if anchor_version == 0 || anchor_version < versions.base {
            return Err(Refusal::AnchorBelowBase);
        }
        if !self.slot(slot.other()).is_good() {
            return Err(Refusal::NoGoodSlot);
        }
        let mut next = self.next()?;
        next.slots[slot.index()] = Slot::Placing { anchor_version };
        next.pending.clear();
        let lowest = next
            .slots
            .iter()
            .filter_map(Slot::anchor_version)
            .min()
            .unwrap_or(versions.base);
        if lowest > versions.base && lowest <= versions.chain_tip {
            // Versions on the chain are consecutive from the base's.
            let index = (lowest - versions.base - 1) as usize;
            next.base = next.chain[index][..ROOT_OBJECT_LEN].to_vec();
            next.chain.drain(..=index);
        }
        next.checked()
    }

    /// The release is in `slot`, read back and checked. Records the rest of
    /// the slot's entry and the rotations that came with the update.
    pub fn placed(
        &self,
        slot: SlotId,
        release: Admitted,
        pending: &[&[u8]],
    ) -> Result<Self, Refusal> {
        let Slot::Placing { anchor_version } = *self.slot(slot) else {
            return Err(Refusal::SlotState);
        };
        if release.anchor_version != anchor_version {
            return Err(Refusal::AnchorChanged);
        }
        if release.sequence == 0 {
            return Err(Refusal::Rollback);
        }
        if release.manifest_sha512 == [0; MANIFEST_HASH_LEN] {
            return Err(Refusal::ManifestHash);
        }
        if self.chain.len() + pending.len() > MAX_ROTATIONS {
            return Err(Refusal::TooManyRotations {
                holder: self.base_holder(),
            });
        }
        let mut next = self.next()?;
        next.pending = pending.iter().map(|rotation| rotation.to_vec()).collect();
        let versions = match next.versions() {
            Ok(versions) => versions,
            // The rotations do not continue the chain one version at a time.
            Err(Refusal::Inconsistent) => return Err(Refusal::RootNotReached),
            Err(other) => return Err(other),
        };
        if release.anchor_version > release.root_version
            || release.root_version > versions.pending_tip
        {
            return Err(Refusal::RootNotReached);
        }
        // The sequence is compared within the release's own key version:
        // the one its admitted root names, read from the stored roots and
        // never from the manifest. A release under an earlier key version
        // than the committed one is refused whatever its sequence; one
        // under the committed version must be above the floor; one under a
        // higher version (reached only by the rotations offered with it)
        // starts a new numbering, and the floor stays until it is good.
        let key = versions
            .key_version(release.root_version)
            .ok_or(Refusal::RootNotReached)?;
        let committed = versions.committed_key();
        if key < committed || (key == committed && release.sequence <= self.good_sequence) {
            return Err(Refusal::Rollback);
        }
        // The release must be under the key version this update commits to.
        if key != versions.pending_key() {
            return Err(Refusal::RootNotReached);
        }
        next.slots[slot.index()] = Slot::Live {
            state: LiveState::Placed,
            release,
        };
        next.checked()
    }

    /// A rotation offered without a release: **always refused**, with
    /// [`Refusal::RotationWithoutRelease`], whatever the rotations are.
    ///
    /// The record has no state for it. Pending rotations are written only
    /// by [`Self::placed`], with the release admitted under the root they
    /// lead to, and whoever can sign a rotation can sign a release under it.
    /// This function exists so the rule has a name and a test, and so a
    /// caller looking for this change finds the refusal.
    pub fn stage_rotations(&self, _rotations: &[&[u8]]) -> Result<Self, Refusal> {
        Err(Refusal::RotationWithoutRelease)
    }

    /// The slot has been chosen to boot.
    pub fn trial(&self, slot: SlotId) -> Result<Self, Refusal> {
        let Slot::Live {
            state: LiveState::Placed,
            release,
        } = *self.slot(slot)
        else {
            return Err(Refusal::SlotState);
        };
        let mut next = self.next()?;
        next.slots[slot.index()] = Slot::Live {
            state: LiveState::Trial,
            release,
        };
        next.checked()
    }

    /// The slot booted and was reported good. In one record: the slot is
    /// good, the floors move, and the pending rotations join the chain.
    ///
    /// The policy epoch floor becomes the new chain tip's own epoch, and
    /// `policy_epoch`, the slot's manifest's, must be that value: the root
    /// sets the epoch and a release cannot raise it. Roots' epochs never
    /// fall along a chain, so the floor only rises. The sequence floor
    /// rises within
    /// a release key version. **It is replaced, even by a lower number, in
    /// exactly one case:** the pending rotations joining the chain raise
    /// the committed release key version, and then the floor becomes this
    /// release's own sequence. Nothing else resets it: not a rotation that
    /// keeps the release pair, not a version a manifest claims, not a
    /// kernel's compiled anchor, not a rotation that is only pending.
    ///
    /// `policy_epoch` is the slot's manifest's, from the signed object.
    pub fn good(&self, slot: SlotId, policy_epoch: u32) -> Result<Self, Refusal> {
        let Slot::Live {
            state: LiveState::Trial,
            release,
        } = *self.slot(slot)
        else {
            return Err(Refusal::SlotState);
        };
        let mut next = self.next()?;
        next.slots[slot.index()] = Slot::Live {
            state: LiveState::Good,
            release,
        };
        let committed = self.versions()?.committed_key();
        next.chain.append(&mut next.pending);
        let versions = next.versions()?;
        if policy_epoch != versions.chain_tip_epoch {
            return Err(Refusal::PolicyEpoch);
        }
        next.policy_epoch = versions.chain_tip_epoch;
        next.good_sequence = if versions.committed_key() > committed {
            release.sequence
        } else {
            self.good_sequence.max(release.sequence)
        };
        next.checked()
    }

    pub fn encode(&self) -> Vec<u8> {
        let rotations = self.chain.len() + self.pending.len();
        let mut out = Vec::with_capacity(MIN_LEN + rotations * ROTATION_LEN);
        out.extend_from_slice(&MAGIC);
        put_u16(&mut out, FORMAT_VERSION);
        put_u32(&mut out, 0);
        put_u64(&mut out, self.generation);
        put_u64(&mut out, self.good_sequence);
        put_u32(&mut out, self.policy_epoch);
        out.push(SLOT_COUNT as u8);
        out.push(self.chain.len() as u8);
        out.push(self.pending.len() as u8);
        out.push(0);
        for slot in &self.slots {
            encode_slot(&mut out, slot);
        }
        out.extend_from_slice(&self.base);
        for rotation in self.chain.iter().chain(&self.pending) {
            out.extend_from_slice(rotation);
        }
        let checksum = Sha512::digest(&out);
        out.extend_from_slice(&checksum);
        out
    }

    /// Read the record at the front of a copy's region. The region may be
    /// longer than the record (a store keeps [`MAX_LEN`] for each copy, and
    /// a shorter record leaves an older one's tail behind it); what follows
    /// the record is not read.
    pub fn decode_region(region: &[u8]) -> Result<Self, Refusal> {
        let counts = region.get(37..39).ok_or(Refusal::Malformed)?;
        let rotations = counts[0] as usize + counts[1] as usize;
        if rotations > MAX_ROTATIONS {
            return Err(Refusal::Malformed);
        }
        let record = region
            .get(..MIN_LEN + rotations * ROTATION_LEN)
            .ok_or(Refusal::Malformed)?;
        Self::decode(record)
    }

    /// Read a record. `bytes` is the whole record and nothing else.
    pub fn decode(bytes: &[u8]) -> Result<Self, Refusal> {
        let mut reader = Reader::new(bytes);
        let malformed = |_| Refusal::Malformed;
        if reader.array::<10>().map_err(malformed)? != MAGIC {
            return Err(Refusal::Malformed);
        }
        if reader.u16().map_err(malformed)? != FORMAT_VERSION {
            return Err(Refusal::Unsupported);
        }
        // The length the two counts call for, before the checksum: a
        // record of the wrong length is malformed, not torn.
        let counts = bytes.get(37..39).ok_or(Refusal::Malformed)?;
        let rotations = counts[0] as usize + counts[1] as usize;
        if rotations > MAX_ROTATIONS || bytes.len() != MIN_LEN + rotations * ROTATION_LEN {
            return Err(Refusal::Malformed);
        }
        let (covered, checksum) = bytes.split_at(bytes.len() - CHECKSUM_LEN);
        if Sha512::digest(covered).as_slice() != checksum {
            return Err(Refusal::Torn);
        }
        if reader.u32().map_err(malformed)? != 0 {
            return Err(Refusal::Malformed);
        }
        let generation = reader.u64().map_err(malformed)?;
        let good_sequence = reader.u64().map_err(malformed)?;
        let policy_epoch = reader.u32().map_err(malformed)?;
        let slot_count = reader.u8().map_err(malformed)? as usize;
        let chain_len = reader.u8().map_err(malformed)? as usize;
        let pending_len = reader.u8().map_err(malformed)? as usize;
        if slot_count != SLOT_COUNT || reader.u8().map_err(malformed)? != 0 {
            return Err(Refusal::Malformed);
        }
        let slots = [decode_slot(&mut reader)?, decode_slot(&mut reader)?];
        let base = reader.take(ROOT_OBJECT_LEN).map_err(malformed)?.to_vec();
        let mut rotations = Vec::with_capacity(chain_len + pending_len);
        for _ in 0..chain_len + pending_len {
            rotations.push(reader.take(ROTATION_LEN).map_err(malformed)?.to_vec());
        }
        let pending = rotations.split_off(chain_len);
        Self {
            generation,
            good_sequence,
            policy_epoch,
            slots,
            base,
            chain: rotations,
            pending,
        }
        .checked()
    }
}

fn encode_slot(out: &mut Vec<u8>, slot: &Slot) {
    let (state, release) = match *slot {
        Slot::Empty => (0, None),
        Slot::Placing { anchor_version } => (
            1,
            Some(Admitted {
                anchor_version,
                root_version: 0,
                sequence: 0,
                manifest_sha512: [0; MANIFEST_HASH_LEN],
            }),
        ),
        Slot::Live { state, release } => (
            match state {
                LiveState::Placed => 2,
                LiveState::Trial => 3,
                LiveState::Good => 4,
            },
            Some(release),
        ),
    };
    let Some(release) = release else {
        out.extend_from_slice(&[0; SLOT_LEN]);
        return;
    };
    out.extend_from_slice(&[state, 0, 0, 0]);
    put_u32(out, release.anchor_version);
    put_u32(out, release.root_version);
    put_u32(out, 0);
    put_u64(out, release.sequence);
    out.extend_from_slice(&release.manifest_sha512);
}

fn decode_slot(reader: &mut Reader<'_>) -> Result<Slot, Refusal> {
    let malformed = |_| Refusal::Malformed;
    let state = reader.u8().map_err(malformed)?;
    let zero: [u8; 3] = reader.array().map_err(malformed)?;
    let anchor_version = reader.u32().map_err(malformed)?;
    let root_version = reader.u32().map_err(malformed)?;
    let zero_too = reader.u32().map_err(malformed)?;
    let sequence = reader.u64().map_err(malformed)?;
    let manifest_sha512: [u8; MANIFEST_HASH_LEN] = reader.array().map_err(malformed)?;
    if zero != [0; 3] || zero_too != 0 {
        return Err(Refusal::Malformed);
    }
    let release = Admitted {
        anchor_version,
        root_version,
        sequence,
        manifest_sha512,
    };
    // An empty slot is all zeros and a placing slot has only its anchor, so
    // each state has one encoding.
    let rest_is_zero = root_version == 0 && sequence == 0 && manifest_sha512 == [0; 64];
    let live = |state| {
        if anchor_version == 0 || root_version == 0 {
            return Err(Refusal::Malformed);
        }
        Ok(Slot::Live { state, release })
    };
    match state {
        0 if anchor_version == 0 && rest_is_zero => Ok(Slot::Empty),
        1 if anchor_version != 0 && rest_is_zero => Ok(Slot::Placing { anchor_version }),
        2 => live(LiveState::Placed),
        3 => live(LiveState::Trial),
        4 => live(LiveState::Good),
        _ => Err(Refusal::Malformed),
    }
}

/// One of the record's two copies on the store.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CopyId {
    A,
    B,
}

impl CopyId {
    pub const fn other(self) -> CopyId {
        match self {
            CopyId::A => CopyId::B,
            CopyId::B => CopyId::A,
        }
    }
}

/// Which copy is the record, and where the next one goes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Selected {
    /// The readable copy with the higher generation, and which one it is.
    /// `None` when neither copy can be read.
    pub current: Option<(CopyId, Record)>,
    /// The copy the next record is written to: never the current one.
    pub write_to: CopyId,
}

/// Choose between the two copies. Each argument is a copy's whole region
/// ([`Record::decode_region`]).
///
/// Every record write goes to the copy that does not hold the current
/// record, with a generation one higher, and is synced. So a power cut
/// leaves the old record readable and the new copy either whole or
/// unreadable; the higher readable generation is the last write that
/// finished. With equal generations (which a correct writer never produces)
/// copy A is taken.
pub fn select(copy_a: &[u8], copy_b: &[u8]) -> Selected {
    let a = Record::decode_region(copy_a).ok();
    let b = Record::decode_region(copy_b).ok();
    let current = match (a, b) {
        (Some(a), Some(b)) if b.generation > a.generation => Some((CopyId::B, b)),
        (Some(a), _) => Some((CopyId::A, a)),
        (None, Some(b)) => Some((CopyId::B, b)),
        (None, None) => None,
    };
    let write_to = current.as_ref().map_or(CopyId::A, |(copy, _)| copy.other());
    Selected { current, write_to }
}

/// What must hold between a record and the one written after it, whatever
/// the change was. The writer checks this before every write.
///
/// 1. The generation rises by exactly one.
/// 2. The policy epoch floor never falls, and neither does the committed
///    release key version. While that version is unchanged the sequence
///    floor never falls. The version rises only in the one change that
///    marks a slot good: the old pending rotations become the end of the
///    chain, none stay pending, the base is the same, one slot goes from
///    `trial` to good with its entry otherwise unchanged, the other slot's
///    entry is untouched, and the floor is that release's own sequence
///    (which may be lower than the old floor).
/// 3. The base never falls, and it is the old base or a root that was on
///    the old chain: the base changes only by dropping verified history.
///
/// These are structural checks on two records. That the rotations are
/// signed, and the release verified under the new tip, is the caller's
/// precondition: nothing here authenticates a root.
pub fn check_step(old: &Record, new: &Record) -> Result<(), Refusal> {
    if old.generation.checked_add(1) != Some(new.generation) || new.policy_epoch < old.policy_epoch
    {
        return Err(Refusal::Inconsistent);
    }
    let old_key = old.release_key_version();
    let new_key = new.release_key_version();
    let floor_kept = if new_key == old_key {
        new.good_sequence >= old.good_sequence
    } else {
        new_key > old_key && crossed_at_good(old, new)
    };
    if !floor_kept {
        return Err(Refusal::Inconsistent);
    }
    let same_base = new.base == old.base;
    let from_chain = old
        .chain
        .iter()
        .any(|rotation| rotation[..ROOT_OBJECT_LEN] == new.base[..]);
    if !(same_base || from_chain) || new.base_version() < old.base_version() {
        return Err(Refusal::Inconsistent);
    }
    Ok(())
}

/// Whether `new` is `old` with its trial slot marked good and its pending
/// rotations joined to the chain, the floor being that release's sequence.
fn crossed_at_good(old: &Record, new: &Record) -> bool {
    let joined = old.chain.iter().chain(&old.pending).eq(new.chain.iter());
    if old.pending.is_empty() || !new.pending.is_empty() || !joined || new.base != old.base {
        return false;
    }
    SlotId::ALL.into_iter().any(|slot| {
        let Slot::Live {
            state: LiveState::Trial,
            release,
        } = *old.slot(slot)
        else {
            return false;
        };
        *new.slot(slot)
            == Slot::Live {
                state: LiveState::Good,
                release,
            }
            && new.slot(slot.other()) == old.slot(slot.other())
            && new.good_sequence == release.sequence
    })
}
