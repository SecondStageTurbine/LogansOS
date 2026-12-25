// SPDX-License-Identifier: MPL-2.0
//! Public key pairs and their identifiers.

use alloc::boxed::Box;
use alloc::vec::Vec;

use pq_core::suite::{Algorithm, SuiteTag};
use sha2::{Digest, Sha512};

use crate::Error;
use crate::wire::Reader;

pub const ED25519_PUBLIC_KEY_LEN: usize = 32;
pub const MLDSA87_PUBLIC_KEY_LEN: usize = pq_core::mldsa87::VERIFYING_KEY_LEN;
/// The encoded size of a [`PublicPair`]: the Ed25519 key, then the ML-DSA-87
/// key.
pub const PUBLIC_PAIR_LEN: usize = ED25519_PUBLIC_KEY_LEN + MLDSA87_PUBLIC_KEY_LEN;
pub const KEY_ID_LEN: usize = 32;

/// The identifier of one public key: the first 32 bytes of
/// SHA-512(suite tag ‖ public key).
pub type KeyId = [u8; KEY_ID_LEN];

/// One signer: an Ed25519 public key and an ML-DSA-87 public key. A pair is
/// authorised, rotated and retired as a unit.
#[derive(Clone, Eq, PartialEq)]
pub struct PublicPair {
    pub ed25519: [u8; ED25519_PUBLIC_KEY_LEN],
    pub mldsa87: Box<[u8; MLDSA87_PUBLIC_KEY_LEN]>,
}

impl core::fmt::Debug for PublicPair {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "PublicPair({:02x?}..)", &self.pair_id()[..4])
    }
}

impl PublicPair {
    pub fn ed25519_id(&self) -> KeyId {
        key_id(Algorithm::Ed25519, &self.ed25519)
    }

    pub fn mldsa87_id(&self) -> KeyId {
        key_id(Algorithm::MlDsa87, self.mldsa87.as_slice())
    }

    /// The identifier of the pair: the first 32 bytes of
    /// SHA-512(Ed25519 key identifier ‖ ML-DSA-87 key identifier).
    pub fn pair_id(&self) -> KeyId {
        let mut hash = Sha512::new();
        hash.update(self.ed25519_id());
        hash.update(self.mldsa87_id());
        first_32(hash)
    }

    pub(crate) fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.ed25519);
        out.extend_from_slice(self.mldsa87.as_slice());
    }

    pub(crate) fn decode(reader: &mut Reader<'_>) -> Result<Self, Error> {
        let ed25519 = reader.array()?;
        let mut mldsa87 = Box::new([0u8; MLDSA87_PUBLIC_KEY_LEN]);
        mldsa87.copy_from_slice(reader.take(MLDSA87_PUBLIC_KEY_LEN)?);
        Ok(Self { ed25519, mldsa87 })
    }
}

/// The identifier of one public key under one algorithm.
pub fn key_id(algorithm: Algorithm, public_key: &[u8]) -> KeyId {
    let mut hash = Sha512::new();
    hash.update(SuiteTag::new(algorithm).encode());
    hash.update(public_key);
    first_32(hash)
}

fn first_32(hash: Sha512) -> KeyId {
    let digest = hash.finalize();
    let mut out = [0u8; KEY_ID_LEN];
    out.copy_from_slice(&digest[..KEY_ID_LEN]);
    out
}
