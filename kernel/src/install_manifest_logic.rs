// SPDX-License-Identifier: MPL-2.0
//! OT-129 rung 2b.3: what the signed release manifest names on an install
//! medium (`docs/THINK-2026-12-13-ot129-2b3-install-admission.md`, 3.2).
//! Pure: xtask builds the manifest from this list and the installer checks
//! the medium against it, and `tools/install-bundle-logic-tests` holds both
//! to a hand-laid example.
//!
//! The manifest is a second boot module, [`MANIFEST_MODULE`], outside the
//! `NEOINST1` bundle. It names everything the installer installs:
//!
//! | What | Kind | Name | Bytes hashed |
//! |---|---|---|---|
//! | The bundle's table | `BootImage` (1) | `install.table` | the module's first 512 bytes |
//! | `esp-512`, `esp-4096`, `slots-512`, `slots-4096` | `BootImage` (1) | `esp.512`, `esp.4096`, `slots.512`, `slots.4096` | the part's stored bytes |
//! | `neofs-seed` | `SystemVolume` (3) | `seed` | the part's stored bytes |
//! | The kernel file | `Kernel` (2) | `kernel` | the file |
//! | Each userland module | `AppBundle` (4) | its slot file name | the file |
//! | The pinned model and vocabulary | `Model` (5) | its `/neofs/` file name | the file |
//!
//! The bundle's own part names do not change; this is the manifest's naming.

extern crate alloc;

use alloc::vec::Vec;

use signed_manifest_core::fresh::Item;
use signed_manifest_core::release::ArtifactKind;

use crate::install_bundle_logic as bundle;

/// Where the image carries the signed release manifest.
pub const MANIFEST_MODULE: &str = "/install/manifest";
/// The manifest's name for the bundle's header and part table.
pub const TABLE_NAME: &str = "install.table";
/// The table's length: the 32-byte header and five 96-byte rows.
pub const TABLE_BYTES: usize = bundle::HEADER_BYTES + 5 * bundle::PART_ENTRY_BYTES;
/// The labels a release for this installer carries.
pub const PRODUCT: &str = "logansos";
pub const PLATFORM: &str = "x86_64-uefi";
/// The slot file name of the kernel.
pub const KERNEL_FILE: &str = "kernel";

/// The manifest's kind and name for a bundle part.
pub fn part_artifact(part: &str) -> Option<(ArtifactKind, &'static str)> {
    Some(match part {
        bundle::ESP_512 => (ArtifactKind::BootImage, "esp.512"),
        bundle::ESP_4096 => (ArtifactKind::BootImage, "esp.4096"),
        bundle::SLOTS_512 => (ArtifactKind::BootImage, "slots.512"),
        bundle::SLOTS_4096 => (ArtifactKind::BootImage, "slots.4096"),
        bundle::NEOFS_SEED => (ArtifactKind::SystemVolume, "seed"),
        _ => return None,
    })
}

/// The manifest's kind for a deployment file (a slot file name).
pub fn deployment_kind(file: &str) -> ArtifactKind {
    if file == KERNEL_FILE {
        ArtifactKind::Kernel
    } else {
        ArtifactKind::AppBundle
    }
}

/// Why the medium's files cannot be listed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ListError {
    /// The bundle is shorter than its table.
    ShortBundle,
    /// A part the manifest has no name for, or one that lies outside the
    /// bundle.
    Part,
}

/// Everything the installer would install, as the manifest names it: the
/// table, the bundle's parts, the deployment files and the pinned model
/// files, in that order.
///
/// `parts` is the bundle's checked part table; `deployment` and `pinned`
/// are (file name, bytes).
pub fn items<'a>(
    bundle_bytes: &'a [u8],
    parts: &[bundle::Part],
    deployment: &[(&'a str, &'a [u8])],
    pinned: &[(&'a str, &'a [u8])],
) -> Result<Vec<Item<'a>>, ListError> {
    let table = bundle_bytes
        .get(..TABLE_BYTES)
        .ok_or(ListError::ShortBundle)?;
    let mut out = Vec::with_capacity(1 + parts.len() + deployment.len() + pinned.len());
    out.push(Item {
        kind: ArtifactKind::BootImage,
        name: TABLE_NAME.as_bytes(),
        bytes: table,
    });
    for part in parts {
        let (kind, name) = part_artifact(&part.name).ok_or(ListError::Part)?;
        let end = part
            .offset
            .checked_add(part.length)
            .ok_or(ListError::Part)?;
        let bytes = usize::try_from(part.offset)
            .ok()
            .zip(usize::try_from(end).ok())
            .and_then(|(from, to)| bundle_bytes.get(from..to))
            .ok_or(ListError::Part)?;
        out.push(Item {
            kind,
            name: name.as_bytes(),
            bytes,
        });
    }
    for (name, bytes) in deployment {
        out.push(Item {
            kind: deployment_kind(name),
            name: name.as_bytes(),
            bytes,
        });
    }
    for (name, bytes) in pinned {
        out.push(Item {
            kind: ArtifactKind::Model,
            name: name.as_bytes(),
            bytes,
        });
    }
    Ok(out)
}
