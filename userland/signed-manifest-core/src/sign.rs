// SPDX-License-Identifier: MPL-2.0
//! Making signed objects. Host signer only: built with the `sign` feature,
//! which no device build enables.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ed25519_dalek::Signer;
use pq_core::mldsa87::{self, Hedge, StackBounds};
use pq_core::{Entropy, Secret};
use zeroize::Zeroizing;

use crate::envelope::{Envelope, MAX_BODY_LEN, Role};
use crate::keys::PublicPair;

/// Why signing produced nothing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SignError {
    /// The body is longer than a verifier accepts.
    BodyTooLong,
    /// The random source failed, ML-DSA-87 signing failed, or the calling
    /// thread has too little stack.
    Primitive(pq_core::Error),
}

/// One signer's private keys, as seeds, with the public pair they give.
/// The seeds are wiped on drop.
pub struct SigningPair {
    ed25519: Secret<32>,
    mldsa87: Secret<32>,
    public: PublicPair,
}

impl SigningPair {
    pub fn from_seeds(
        ed25519: Secret<32>,
        mldsa87: Secret<32>,
        stack: StackBounds,
    ) -> Result<Self, SignError> {
        let public = PublicPair {
            ed25519: ed25519_key(&ed25519).verifying_key().to_bytes(),
            mldsa87: Box::new(
                mldsa87::verifying_key(stack, &mldsa87).map_err(SignError::Primitive)?,
            ),
        };
        Ok(Self {
            ed25519,
            mldsa87,
            public,
        })
    }

    /// Make a new pair. Reads 64 bytes from `entropy`: the Ed25519 seed,
    /// then the ML-DSA-87 seed.
    pub fn generate(entropy: &mut dyn Entropy, stack: StackBounds) -> Result<Self, SignError> {
        let mut ed25519 = Secret::from_bytes([0u8; 32]);
        let mut mldsa87 = Secret::from_bytes([0u8; 32]);
        for seed in [&mut ed25519, &mut mldsa87] {
            // Wiped when it goes out of scope, also when the fill fails.
            let mut bytes = Zeroizing::new([0u8; 32]);
            entropy
                .fill(bytes.as_mut_slice())
                .map_err(|e| SignError::Primitive(e.into()))?;
            *seed = Secret::from_bytes(*bytes);
        }
        Self::from_seeds(ed25519, mldsa87, stack)
    }

    pub fn public(&self) -> PublicPair {
        self.public.clone()
    }
}

fn ed25519_key(seed: &Secret<32>) -> ed25519_dalek::SigningKey {
    ed25519_dalek::SigningKey::from_bytes(seed.as_bytes())
}

/// Sign `body` as `role` with both keys of `pair`; returns the envelope.
///
/// The caller encodes the body with [`crate::root::RootMetadata::encode`] or
/// [`crate::release::ReleaseManifest::encode`]; this function signs the bytes
/// it is given and does not interpret them.
pub fn sign(
    role: Role,
    body: &[u8],
    pair: &SigningPair,
    hedge: Hedge<'_>,
    stack: StackBounds,
) -> Result<Vec<u8>, SignError> {
    if body.len() > MAX_BODY_LEN {
        return Err(SignError::BodyTooLong);
    }
    let public = &pair.public;
    let message = crate::envelope::signed_message(role, body);
    let ed25519_signature = ed25519_key(&pair.ed25519).sign(&message).to_bytes();
    let mldsa87_signature =
        mldsa87::sign(stack, &pair.mldsa87, &message, role.mldsa_context(), hedge)
            .map_err(SignError::Primitive)?;
    Ok(Envelope {
        role,
        body,
        ed25519_key_id: public.ed25519_id(),
        ed25519_signature,
        mldsa87_key_id: public.mldsa87_id(),
        mldsa87_signature: &mldsa87_signature,
    }
    .encode())
}

/// A root rotation object: `body` signed by the new root pair, then by the
/// old one. Both signatures are deterministic.
pub fn sign_rotation(
    body: &[u8],
    new_root: &SigningPair,
    old_root: &SigningPair,
    stack: StackBounds,
) -> Result<Vec<u8>, SignError> {
    let mut out = sign(Role::Root, body, new_root, Hedge::Deterministic, stack)?;
    out.extend(sign(
        Role::Root,
        body,
        old_root,
        Hedge::Deterministic,
        stack,
    )?);
    Ok(out)
}
