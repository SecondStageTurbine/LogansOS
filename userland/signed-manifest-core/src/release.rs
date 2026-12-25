// SPDX-License-Identifier: MPL-2.0
//! A release manifest: exactly which bytes make up a release.
//!
//! Body layout:
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | 0 | 32 | identifier of the release pair that must sign this |
//! | 32 | 4 | release key version |
//! | 36 | 4 | policy epoch |
//! | 40 | 4 | kernel root version: the version of the root metadata the release's kernel was built against, from 1 |
//! | 44 | 8 | sequence number, from 1 |
//! | 52 | 8 | lowest installed sequence this may be applied over |
//! | 60 | 16 | product, ASCII, zero-padded |
//! | 76 | 16 | platform, ASCII, zero-padded |
//! | 92 | 2, 2, 2, 4 | version: major, minor, patch, build |
//! | 102 | 8 | created, seconds since the Unix epoch |
//! | 110 | 8 | expires, seconds since the Unix epoch; 0 for none |
//! | 118 | 4 | digest suite tag (SHA-512) |
//! | 122 | 2 | artifact count, 1 to 256 |
//! | 124 | … | artifacts, strictly ascending by (kind, name) |
//!
//! The kernel root version (rung 2b's "anchor version") says which root the
//! kernel in this release carries as its compiled anchor. It is signed with
//! the rest, so a device can decide from the manifest, before it boots the
//! kernel, whether that anchor is on its chain; and the kernel's own boot
//! check can be held to it.
//!
//! Each artifact: kind (1) ‖ name length (1) ‖ name (1 to 64 bytes of
//! `a-z 0-9 . _ -`) ‖ length (8) ‖ SHA-512 digest (64).

use alloc::vec::Vec;

use pq_core::suite::{Algorithm, SuiteTag, TAG_LEN};

use crate::Error;
use crate::keys::KeyId;
use crate::wire::{Reader, put_u16, put_u32, put_u64};

pub const LABEL_LEN: usize = 16;
pub const DIGEST_LEN: usize = 64;
pub const MAX_NAME_LEN: usize = 64;
pub const MAX_ARTIFACTS: usize = 256;
/// The bytes before the first artifact.
pub const RELEASE_FIXED_LEN: usize = 124;

/// What an artifact is. An unknown kind is refused, never skipped.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ArtifactKind {
    BootImage = 1,
    Kernel = 2,
    SystemVolume = 3,
    AppBundle = 4,
    Model = 5,
}

impl ArtifactKind {
    fn from_byte(byte: u8) -> Result<Self, Error> {
        match byte {
            1 => Ok(Self::BootImage),
            2 => Ok(Self::Kernel),
            3 => Ok(Self::SystemVolume),
            4 => Ok(Self::AppBundle),
            5 => Ok(Self::Model),
            _ => Err(Error::Unsupported),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Artifact {
    pub kind: ArtifactKind,
    pub name: Vec<u8>,
    pub length: u64,
    pub digest: [u8; DIGEST_LEN],
}

impl Artifact {
    fn sort_key(&self) -> (ArtifactKind, &[u8]) {
        (self.kind, &self.name)
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Version {
    pub major: u16,
    pub minor: u16,
    pub patch: u16,
    pub build: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseManifest {
    pub release_pair_id: KeyId,
    pub release_key_version: u32,
    pub policy_epoch: u32,
    /// The version of the root metadata the release's kernel was built
    /// against (its compiled anchor). From 1.
    pub kernel_root_version: u32,
    pub sequence: u64,
    pub min_installed_sequence: u64,
    pub product: [u8; LABEL_LEN],
    pub platform: [u8; LABEL_LEN],
    pub version: Version,
    pub created: u64,
    pub expires: u64,
    pub artifacts: Vec<Artifact>,
}

/// A zero-padded label from text. `None` if it is empty, too long, or has a
/// character outside `a-z 0-9 . _ -`.
pub fn label(text: &str) -> Option<[u8; LABEL_LEN]> {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > LABEL_LEN || !bytes.iter().all(|b| name_byte(*b)) {
        return None;
    }
    let mut out = [0u8; LABEL_LEN];
    out[..bytes.len()].copy_from_slice(bytes);
    Some(out)
}

fn name_byte(byte: u8) -> bool {
    matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-')
}

fn check_label(label: &[u8; LABEL_LEN]) -> Result<(), Error> {
    let used = label.iter().position(|b| *b == 0).unwrap_or(LABEL_LEN);
    let (text, padding) = label.split_at(used);
    if text.is_empty() || !text.iter().all(|b| name_byte(*b)) || padding.iter().any(|b| *b != 0) {
        return Err(Error::Malformed);
    }
    Ok(())
}

impl ReleaseManifest {
    /// Encode the body. Fails if the manifest breaks a rule the decoder
    /// enforces, so nothing can be signed that a verifier would refuse as
    /// malformed.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        self.check()?;
        let mut out = Vec::with_capacity(RELEASE_FIXED_LEN + self.artifacts.len() * 140);
        out.extend_from_slice(&self.release_pair_id);
        put_u32(&mut out, self.release_key_version);
        put_u32(&mut out, self.policy_epoch);
        put_u32(&mut out, self.kernel_root_version);
        put_u64(&mut out, self.sequence);
        put_u64(&mut out, self.min_installed_sequence);
        out.extend_from_slice(&self.product);
        out.extend_from_slice(&self.platform);
        put_u16(&mut out, self.version.major);
        put_u16(&mut out, self.version.minor);
        put_u16(&mut out, self.version.patch);
        put_u32(&mut out, self.version.build);
        put_u64(&mut out, self.created);
        put_u64(&mut out, self.expires);
        out.extend_from_slice(&SuiteTag::new(Algorithm::Sha512).encode());
        put_u16(&mut out, self.artifacts.len() as u16);
        for artifact in &self.artifacts {
            out.push(artifact.kind as u8);
            out.push(artifact.name.len() as u8);
            out.extend_from_slice(&artifact.name);
            put_u64(&mut out, artifact.length);
            out.extend_from_slice(&artifact.digest);
        }
        Ok(out)
    }

    pub fn decode(body: &[u8]) -> Result<Self, Error> {
        let mut reader = Reader::new(body);
        let release_pair_id = reader.array()?;
        let release_key_version = reader.u32()?;
        let policy_epoch = reader.u32()?;
        let kernel_root_version = reader.u32()?;
        let sequence = reader.u64()?;
        let min_installed_sequence = reader.u64()?;
        let product = reader.array()?;
        let platform = reader.array()?;
        let version = Version {
            major: reader.u16()?,
            minor: reader.u16()?,
            patch: reader.u16()?,
            build: reader.u32()?,
        };
        let created = reader.u64()?;
        let expires = reader.u64()?;
        let digest = SuiteTag::decode(reader.take(TAG_LEN)?).map_err(|_| Error::Unsupported)?;
        if digest.algorithm != Algorithm::Sha512 {
            return Err(Error::Unsupported);
        }
        let count = usize::from(reader.u16()?);
        if count == 0 || count > MAX_ARTIFACTS {
            return Err(Error::Malformed);
        }
        let mut artifacts = Vec::with_capacity(count);
        for _ in 0..count {
            let kind = ArtifactKind::from_byte(reader.u8()?)?;
            let name_len = usize::from(reader.u8()?);
            let name = reader.take(name_len)?.to_vec();
            artifacts.push(Artifact {
                kind,
                name,
                length: reader.u64()?,
                digest: reader.array()?,
            });
        }
        reader.finish()?;
        let manifest = Self {
            release_pair_id,
            release_key_version,
            policy_epoch,
            kernel_root_version,
            sequence,
            min_installed_sequence,
            product,
            platform,
            version,
            created,
            expires,
            artifacts,
        };
        manifest.check()?;
        Ok(manifest)
    }

    /// The rules one manifest must satisfy by itself.
    fn check(&self) -> Result<(), Error> {
        check_label(&self.product)?;
        check_label(&self.platform)?;
        if self.release_key_version == 0
            || self.kernel_root_version == 0
            || self.sequence == 0
            || self.min_installed_sequence >= self.sequence
            || (self.expires != 0 && self.expires < self.created)
            || self.artifacts.is_empty()
            || self.artifacts.len() > MAX_ARTIFACTS
        {
            return Err(Error::Malformed);
        }
        for artifact in &self.artifacts {
            if artifact.name.is_empty()
                || artifact.name.len() > MAX_NAME_LEN
                || !artifact.name.iter().all(|b| name_byte(*b))
            {
                return Err(Error::Malformed);
            }
        }
        // Strictly ascending: sorted, and no (kind, name) twice.
        if !self
            .artifacts
            .windows(2)
            .all(|pair| pair[0].sort_key() < pair[1].sort_key())
        {
            return Err(Error::Malformed);
        }
        Ok(())
    }

    /// The artifact with this kind and name.
    pub fn artifact(&self, kind: ArtifactKind, name: &[u8]) -> Option<&Artifact> {
        self.artifacts
            .iter()
            .find(|a| a.kind == kind && a.name == name)
    }
}
