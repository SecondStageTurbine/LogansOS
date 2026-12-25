// SPDX-License-Identifier: MPL-2.0
//! Root metadata: which pair is the root, and which pair may sign releases.
//!
//! Body layout (5264 bytes):
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | 0 | 4 | root version, from 1, +1 per rotation |
//! | 4 | 4 | policy epoch |
//! | 8 | 2624 | root pair: Ed25519 key (32), ML-DSA-87 key (2592) |
//! | 2632 | 4 | release key version |
//! | 2636 | 2624 | release pair |
//! | 5260 | 4 | lowest release key version still accepted |

use alloc::vec::Vec;

use crate::Error;
use crate::keys::{PUBLIC_PAIR_LEN, PublicPair};
use crate::wire::{Reader, put_u32};

pub const ROOT_BODY_LEN: usize = 4 + 4 + PUBLIC_PAIR_LEN + 4 + PUBLIC_PAIR_LEN + 4;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RootMetadata {
    pub root_version: u32,
    pub policy_epoch: u32,
    pub root: PublicPair,
    pub release_key_version: u32,
    pub release: PublicPair,
    pub min_release_key_version: u32,
}

impl RootMetadata {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(ROOT_BODY_LEN);
        put_u32(&mut out, self.root_version);
        put_u32(&mut out, self.policy_epoch);
        self.root.encode(&mut out);
        put_u32(&mut out, self.release_key_version);
        self.release.encode(&mut out);
        put_u32(&mut out, self.min_release_key_version);
        out
    }

    pub fn decode(body: &[u8]) -> Result<Self, Error> {
        let mut reader = Reader::new(body);
        let metadata = Self {
            root_version: reader.u32()?,
            policy_epoch: reader.u32()?,
            root: PublicPair::decode(&mut reader)?,
            release_key_version: reader.u32()?,
            release: PublicPair::decode(&mut reader)?,
            min_release_key_version: reader.u32()?,
        };
        reader.finish()?;
        metadata.check()?;
        Ok(metadata)
    }

    /// The rules one root metadata object must satisfy by itself.
    fn check(&self) -> Result<(), Error> {
        // Versions start at 1, and the release key this root names must be
        // one it still accepts.
        if self.root_version == 0
            || self.release_key_version == 0
            || self.min_release_key_version == 0
            || self.min_release_key_version > self.release_key_version
        {
            return Err(Error::Malformed);
        }
        // The root never signs releases itself.
        if self.root == self.release
            || self.root.ed25519 == self.release.ed25519
            || self.root.mldsa87 == self.release.mldsa87
        {
            return Err(Error::Malformed);
        }
        Ok(())
    }
}
