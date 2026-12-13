// SPDX-License-Identifier: MPL-2.0
//! The admission decision (OT-129 rung 2b.2): pure functions over the
//! compiled anchor, the trust record, and the objects an update brings.
//!
//! Three questions, three entry points
//! (`docs/THINK-2026-12-06-ot129-2b-signed-admission.md`, 4.3 and 4.6):
//!
//! - [`admit`]: may this update be placed over what is here? Everything is
//!   decided before anything is written; the answer carries the two records
//!   to write (`placing`, then `placed`).
//! - [`boot_root`]: which root does this kernel trust for a slot, given its
//!   compiled anchor and the record?
//! - [`crate::verify::verify_bootable`]: may this slot, admitted earlier,
//!   still run?
//!
//! None of them reads a clock, a disk or a setting. "Admission off" is a
//! refusal, never a weaker check: no input skips a signature.

use alloc::vec::Vec;

use pq_core::mldsa87::StackBounds;
use sha2::{Digest, Sha512};

use crate::Error;
use crate::release::LABEL_LEN;
use crate::trust::{
    Admitted, LiveState, MANIFEST_HASH_LEN, MAX_ROTATIONS, ROOT_OBJECT_LEN, Record, Refusal, Slot,
    SlotId,
};
use crate::verify::{Device, TrustedRoot, VerifiedRelease, verify_release};

/// Why new updates are not being admitted at all. The last verified
/// deployment stays as it is in every case.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Off {
    /// Switched off by the caller: the run-time kill-switch.
    Disabled,
    /// No readable record: the floors are unknown.
    NoRecord,
    /// A rotation on the record's own chain, above this kernel's anchor,
    /// does not verify.
    ChainDamaged,
    /// The running kernel's anchor is reached only by pending rotations:
    /// the running release has not been marked good.
    RunningOnTrial,
}

/// How the compiled anchor fails against the record (4.6).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnchorRefusal {
    /// The anchor is below the record's base: a root this device retired.
    BelowBase,
    /// The anchor's version is beyond everything the record reaches.
    NotReached,
    /// The record has another root at the anchor's version.
    Fork,
}

/// Why an update was not admitted, or a slot's root not established. One
/// value per rule.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refused {
    /// Admission is off; nothing was checked further.
    Off(Off),
    /// The running kernel's compiled anchor and the record disagree.
    Anchor(AnchorRefusal),
    /// An object failed the verifier: a signature, a key, the epoch, the
    /// sequence, the device, the expiry, a rotation's step.
    Object(Error),
    /// The record refuses the change: the slot, the base, the cap, the
    /// floor.
    Record(Refusal),
}

/// How far along the record's rotations a root is taken.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Upto {
    /// The chain: what has been marked good.
    Committed,
    /// The chain and the pending rotations.
    Pending,
}

/// The root a walk from the anchor reached.
struct Walk {
    root: TrustedRoot,
    /// Every rotation asked for verified.
    complete: bool,
}

/// Find the anchor on the record, byte for byte, and verify the rotations
/// above it, in order, stopping at the first that fails.
fn walk(anchor: &[u8], record: &Record, upto: Upto, stack: StackBounds) -> Result<Walk, Refused> {
    // The anchor verifies under its own root pair before anything on the
    // record is compared with it.
    let mut root = TrustedRoot::anchor(anchor, stack).map_err(Refused::Object)?;
    let version = root.metadata().root_version;
    let base = record.base_version();
    if version < base {
        return Err(Refused::Anchor(AnchorRefusal::BelowBase));
    }
    let committed = record.chain().len();
    let rotations: Vec<&[u8]> = match upto {
        Upto::Committed => record.chain().collect(),
        Upto::Pending => record.chain().chain(record.pending()).collect(),
    };
    // `rotations[i]` leads to version `base + 1 + i`.
    let above = (version - base) as usize;
    let stored = match above.checked_sub(1) {
        None => record.base(),
        Some(index) => match rotations.get(index) {
            Some(rotation) => rotation.get(..ROOT_OBJECT_LEN).unwrap_or(&[]),
            None => {
                let pending_reach = committed + record.pending().len();
                return Err(if upto == Upto::Committed && above <= pending_reach {
                    Refused::Off(Off::RunningOnTrial)
                } else {
                    Refused::Anchor(AnchorRefusal::NotReached)
                });
            }
        },
    };
    if stored != anchor {
        return Err(Refused::Anchor(AnchorRefusal::Fork));
    }
    let mut complete = true;
    for rotation in &rotations[above..] {
        match root.advance(rotation, stack) {
            Ok(next) => root = next,
            Err(Error::StackTooSmall) => return Err(Refused::Object(Error::StackTooSmall)),
            Err(_) => {
                complete = false;
                break;
            }
        }
    }
    Ok(Walk { root, complete })
}

/// What an update brings and where it is going.
#[derive(Clone, Copy, Debug)]
pub struct Update<'a> {
    /// The signed release manifest object.
    pub manifest: &'a [u8],
    /// The root rotations that came with it, lowest version first.
    pub rotations: &'a [&'a [u8]],
    /// The slot it is to be placed in.
    pub slot: SlotId,
}

/// The device, as the caller knows it.
#[derive(Clone, Copy, Debug)]
pub struct Host<'a> {
    /// The running kernel's compiled anchor: a root metadata object.
    pub anchor: &'a [u8],
    /// The trust record, if one could be read.
    pub record: Option<&'a Record>,
    /// The run-time kill-switch: `false` refuses every update.
    pub admission_enabled: bool,
    pub product: &'a [u8; LABEL_LEN],
    pub platform: &'a [u8; LABEL_LEN],
    /// The time, only when the clock is confirmed.
    pub now: Option<u64>,
}

/// An admitted update: what was verified, and the records to write.
#[derive(Clone, Debug)]
pub struct Admission {
    /// The verified manifest; its artifact checks are used as each part is
    /// copied and again when it is read back.
    pub release: VerifiedRelease,
    /// The root the manifest was verified under.
    pub root: TrustedRoot,
    /// What the record will hold for the slot.
    pub admitted: Admitted,
    /// The record to write before anything is copied into the slot.
    pub placing: Record,
    /// The record to write once every part has been read back and checked.
    pub placed: Record,
}

/// The SHA-512 the record keeps of a manifest object.
pub fn manifest_sha512(object: &[u8]) -> [u8; MANIFEST_HASH_LEN] {
    Sha512::digest(object).into()
}

/// May this update be placed? Decided in full before anything is written.
///
/// In order:
/// 1. admission is on, and there is a record;
/// 2. the running kernel's anchor is on the record's committed chain, byte
///    for byte, and every rotation above it verifies;
/// 3. the update brings no more than the cap of rotations, and each
///    verifies as one step from the root before it;
/// 4. the manifest verifies under the root those rotations reach: both
///    signatures, the release key, the epoch, the sequence within its key
///    version, the product and platform, the expiry when the time is known;
/// 5. the record accepts `placing` (the other slot is good, the kernel's
///    anchor version is not below the base) and then `placed` (the cap
///    after the base has moved, the root reached, the floor).
pub fn admit(
    host: &Host<'_>,
    update: &Update<'_>,
    stack: StackBounds,
) -> Result<Admission, Refused> {
    if !host.admission_enabled {
        return Err(Refused::Off(Off::Disabled));
    }
    let record = host.record.ok_or(Refused::Off(Off::NoRecord))?;
    let walked = walk(host.anchor, record, Upto::Committed, stack)?;
    if !walked.complete {
        return Err(Refused::Off(Off::ChainDamaged));
    }
    // Bounds the signature work an update can ask for. The exact cap, after
    // the base has moved, is `placed`'s.
    if update.rotations.len() > MAX_ROTATIONS {
        return Err(Refused::Record(Refusal::TooManyRotations {
            holder: record.base_holder(),
        }));
    }
    let root = walked
        .root
        .advance_all(update.rotations, stack)
        .map_err(Refused::Object)?;
    let device = Device {
        product: host.product,
        platform: host.platform,
        installed_release_key_version: record.release_key_version(),
        installed_sequence: record.good_sequence(),
        policy_epoch: record.policy_epoch(),
    };
    let release = verify_release(&root, update.manifest, &device, host.now, stack)
        .map_err(Refused::Object)?;
    let manifest = release.manifest();
    let admitted = Admitted {
        anchor_version: manifest.kernel_root_version,
        root_version: root.metadata().root_version,
        sequence: manifest.sequence,
        manifest_sha512: manifest_sha512(update.manifest),
    };
    let placing = record
        .placing(update.slot, admitted.anchor_version)
        .map_err(Refused::Record)?;
    let placed = placing
        .placed(update.slot, admitted, update.rotations)
        .map_err(Refused::Record)?;
    Ok(Admission {
        release,
        root,
        admitted,
        placing,
        placed,
    })
}

/// The root a kernel trusts for one slot, and whether it may admit updates.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BootRoot {
    /// The root to give [`crate::verify::verify_bootable`].
    pub root: TrustedRoot,
    /// The epoch floor: the record's, or `None` when there is no record.
    pub policy_epoch_floor: Option<u32>,
    /// The SHA-512 the record holds for the slot's manifest, or `None`
    /// when there is no record.
    pub manifest_sha512: Option<[u8; MANIFEST_HASH_LEN]>,
    /// Why admission is off, if it is.
    pub admission_off: Option<Off>,
}

/// Which root does this kernel trust for `slot` (4.6)?
///
/// - No record: the anchor itself, floors unknown, admission off.
/// - The slot is `empty` or `placing`: refused; it is never bootable.
/// - The anchor is below the base, beyond what the record reaches, or not
///   the root the record has at its version: refused.
/// - Otherwise the rotations above the anchor are verified in order: for a
///   `good` slot the chain, for a `placed` or `trial` slot the chain and
///   the pending rotations. If one fails, the root is the highest one
///   reached before it, and admission is off.
pub fn boot_root(
    anchor: &[u8],
    record: Option<&Record>,
    slot: SlotId,
    stack: StackBounds,
) -> Result<BootRoot, Refused> {
    let Some(record) = record else {
        return Ok(BootRoot {
            root: TrustedRoot::anchor(anchor, stack).map_err(Refused::Object)?,
            policy_epoch_floor: None,
            manifest_sha512: None,
            admission_off: Some(Off::NoRecord),
        });
    };
    let Slot::Live { state, release } = record.slot(slot) else {
        return Err(Refused::Record(Refusal::SlotState));
    };
    let upto = match state {
        LiveState::Good => Upto::Committed,
        LiveState::Placed | LiveState::Trial => Upto::Pending,
    };
    let walked = match walk(anchor, record, upto, stack) {
        // A good slot's kernel is never reached by pending rotations only.
        Err(Refused::Off(Off::RunningOnTrial)) => {
            return Err(Refused::Anchor(AnchorRefusal::NotReached));
        }
        other => other?,
    };
    Ok(BootRoot {
        root: walked.root,
        policy_epoch_floor: Some(record.policy_epoch()),
        manifest_sha512: Some(release.manifest_sha512),
        admission_off: (!walked.complete).then_some(Off::ChainDamaged),
    })
}
