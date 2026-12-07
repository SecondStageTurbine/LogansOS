// SPDX-License-Identifier: MPL-2.0
//! The hybrid key-exchange group X25519MLKEM768 for TLS 1.3 (OT-129 rung
//! 1.2), and a fallible X25519 group to stand beside it.
//!
//! This module composes; it implements no primitive. ML-KEM-768 is
//! `pq-core`'s (the `ml-kem` crate behind it), X25519 is `x25519-dalek`'s,
//! the constant-time comparison is `subtle`'s.
//!
//! **Layout** (draft-ietf-tls-ecdhe-mlkem-05 sections 4.1 to 4.3; the TLS
//! group number is `0x11ec`):
//!
//! | Message | Bytes |
//! |---|---|
//! | client share (1216) | ML-KEM encapsulation key (1184), then X25519 public key (32) |
//! | server share (1120) | ML-KEM ciphertext (1088), then X25519 public key (32) |
//! | shared secret (64) | ML-KEM shared secret (32), then X25519 shared secret (32) |
//!
//! The secret is the plain concatenation: no length prefix, no hash.
//!
//! **Rules this module keeps itself** (the plan's section 13):
//!
//! - *An all-zero X25519 result is refused* (13.1), on every path that
//!   computes one, before anything is concatenated. A peer share of low
//!   order would otherwise remove the classical half silently. The check is
//!   on the X25519 half alone and in constant time.
//! - *Every random draw can fail and none panics* (13.2). All randomness
//!   comes through the group's [`Fill`]. A failed draw is
//!   `Error::FailedToGetRandomBytes`: no retry, no earlier key, no fixed key.
//!   The provider's own X25519 group draws through a source that panics, so
//!   it is not reused here; [`X25519Group`] replaces it when this feature is
//!   on.
//! - *TLS 1.3 only* for the hybrid group.
//!
//! **Draw order**, fixed so a test can fail exactly one draw:
//! client `start`: the ML-KEM seed (64 bytes), then the X25519 key (32).
//! Server `start_and_complete`: the encapsulation randomness (32), then the
//! X25519 key (32).
//!
//! **Secrets.** The ML-KEM seed and shared secrets are `pq_core::Secret`s and
//! the X25519 key and the assembled secret are `Zeroizing`: each is wiped on
//! drop. Copies the backends make internally are a named residual for
//! per-connection key-exchange secrets (J.c.'s decision, plan section 12.3).

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec::Vec;

use pq_core::mlkem768;
use pq_core::{Entropy, EntropyError, Secret};
use rustls::crypto::{ActiveKeyExchange, CompletedKeyExchange, SharedSecret, SupportedKxGroup};
use rustls::{Error, NamedGroup, PeerMisbehaved, ProtocolVersion};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

/// Length of an X25519 public key, private key and shared secret.
pub const X25519_LEN: usize = 32;
/// The client's share: encapsulation key, then X25519 public key.
pub const CLIENT_SHARE_LEN: usize = mlkem768::ENCAPSULATION_KEY_LEN + X25519_LEN;
/// The server's share: ciphertext, then X25519 public key.
pub const SERVER_SHARE_LEN: usize = mlkem768::CIPHERTEXT_LEN + X25519_LEN;
/// The secret handed to TLS: ML-KEM's, then X25519's.
pub const SHARED_SECRET_LEN: usize = mlkem768::SHARED_SECRET_LEN + X25519_LEN;

/// A random source: fill all of the buffer with fresh random bytes, or fail.
/// It must never report success after a partial or predictable fill.
pub type Fill = fn(&mut [u8]) -> Result<(), EntropyError>;

struct Source(Fill);

impl Entropy for Source {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), EntropyError> {
        (self.0)(out)
    }
}

fn bad_share() -> Error {
    Error::PeerMisbehaved(PeerMisbehaved::InvalidKeyShare)
}

fn kem_error(err: pq_core::Error) -> Error {
    match err {
        pq_core::Error::Entropy => Error::FailedToGetRandomBytes,
        _ => bad_share(),
    }
}

/// A fresh X25519 private key and its public key.
fn x25519_keypair(fill: Fill) -> Result<(Zeroizing<[u8; X25519_LEN]>, [u8; X25519_LEN]), Error> {
    let mut private = Zeroizing::new([0u8; X25519_LEN]);
    fill(&mut private[..]).map_err(|_| Error::FailedToGetRandomBytes)?;
    let public = x25519_dalek::x25519(*private, x25519_dalek::X25519_BASEPOINT_BYTES);
    Ok((private, public))
}

/// X25519 with the peer's share, refusing an all-zero result (13.1).
fn x25519_shared(
    private: &Zeroizing<[u8; X25519_LEN]>,
    peer: &[u8],
) -> Result<Zeroizing<[u8; X25519_LEN]>, Error> {
    let peer: [u8; X25519_LEN] = peer.try_into().map_err(|_| bad_share())?;
    let shared = Zeroizing::new(x25519_dalek::x25519(**private, peer));
    if bool::from(shared.ct_eq(&[0u8; X25519_LEN])) {
        return Err(bad_share());
    }
    Ok(shared)
}

/// The secret TLS gets: ML-KEM's half, then X25519's.
fn combine(
    kem: &Secret<{ mlkem768::SHARED_SECRET_LEN }>,
    classical: &Zeroizing<[u8; X25519_LEN]>,
) -> SharedSecret {
    let mut both = Zeroizing::new([0u8; SHARED_SECRET_LEN]);
    both[..mlkem768::SHARED_SECRET_LEN].copy_from_slice(kem.as_bytes());
    both[mlkem768::SHARED_SECRET_LEN..].copy_from_slice(&classical[..]);
    SharedSecret::from(&both[..])
}

/// X25519MLKEM768.
#[derive(Debug)]
pub struct HybridGroup {
    fill: Fill,
}

impl HybridGroup {
    pub const fn new(fill: Fill) -> Self {
        Self { fill }
    }
}

impl SupportedKxGroup for HybridGroup {
    fn name(&self) -> NamedGroup {
        NamedGroup::X25519MLKEM768
    }

    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        let (seed, encapsulation_key) =
            mlkem768::keygen(&mut Source(self.fill)).map_err(kem_error)?;
        let (x25519_private, x25519_public) = x25519_keypair(self.fill)?;
        let mut share = Vec::with_capacity(CLIENT_SHARE_LEN);
        share.extend_from_slice(&encapsulation_key);
        share.extend_from_slice(&x25519_public);
        Ok(Box::new(HybridClient {
            seed,
            x25519_private,
            share,
        }))
    }

    fn start_and_complete(&self, client_share: &[u8]) -> Result<CompletedKeyExchange, Error> {
        if client_share.len() != CLIENT_SHARE_LEN {
            return Err(bad_share());
        }
        let (encapsulation_key, client_x25519) =
            client_share.split_at(mlkem768::ENCAPSULATION_KEY_LEN);
        // Checks the key (length, then FIPS 203's modulus check) before it
        // draws anything.
        let (ciphertext, kem_secret) =
            mlkem768::encapsulate(encapsulation_key, &mut Source(self.fill)).map_err(kem_error)?;
        let (x25519_private, x25519_public) = x25519_keypair(self.fill)?;
        let classical = x25519_shared(&x25519_private, client_x25519)?;
        let mut share = Vec::with_capacity(SERVER_SHARE_LEN);
        share.extend_from_slice(&ciphertext);
        share.extend_from_slice(&x25519_public);
        Ok(CompletedKeyExchange {
            group: self.name(),
            pub_key: share,
            secret: combine(&kem_secret, &classical),
        })
    }

    fn usable_for_version(&self, version: ProtocolVersion) -> bool {
        version == ProtocolVersion::TLSv1_3
    }
}

struct HybridClient {
    seed: Secret<{ mlkem768::SEED_LEN }>,
    x25519_private: Zeroizing<[u8; X25519_LEN]>,
    share: Vec<u8>,
}

impl ActiveKeyExchange for HybridClient {
    fn complete(self: Box<Self>, server_share: &[u8]) -> Result<SharedSecret, Error> {
        if server_share.len() != SERVER_SHARE_LEN {
            return Err(bad_share());
        }
        let (ciphertext, server_x25519) = server_share.split_at(mlkem768::CIPHERTEXT_LEN);
        // A well-sized ciphertext always gives a secret. An altered one gives
        // the rejection secret, and the handshake then fails its MAC.
        let kem_secret = mlkem768::decapsulate(&self.seed, ciphertext).map_err(kem_error)?;
        let classical = x25519_shared(&self.x25519_private, server_x25519)?;
        Ok(combine(&kem_secret, &classical))
    }

    fn pub_key(&self) -> &[u8] {
        &self.share
    }

    fn group(&self) -> NamedGroup {
        NamedGroup::X25519MLKEM768
    }

    /// The X25519 half, which rustls may send as a second, classical share
    /// when X25519 is configured too (the browsing profile).
    fn hybrid_component(&self) -> Option<(NamedGroup, &[u8])> {
        Some((
            NamedGroup::X25519,
            &self.share[mlkem768::ENCAPSULATION_KEY_LEN..],
        ))
    }

    /// The server chose the classical share: X25519 alone, same checks.
    fn complete_hybrid_component(
        self: Box<Self>,
        server_x25519: &[u8],
    ) -> Result<SharedSecret, Error> {
        let classical = x25519_shared(&self.x25519_private, server_x25519)?;
        Ok(SharedSecret::from(&classical[..]))
    }
}

/// X25519 alone, drawing through [`Fill`] and refusing an all-zero result.
/// It replaces the provider's X25519 group when `tls-hybrid` is on.
#[derive(Debug)]
pub struct X25519Group {
    fill: Fill,
}

impl X25519Group {
    pub const fn new(fill: Fill) -> Self {
        Self { fill }
    }
}

impl SupportedKxGroup for X25519Group {
    fn name(&self) -> NamedGroup {
        NamedGroup::X25519
    }

    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        let (private, public) = x25519_keypair(self.fill)?;
        Ok(Box::new(X25519Client { private, public }))
    }
}

struct X25519Client {
    private: Zeroizing<[u8; X25519_LEN]>,
    public: [u8; X25519_LEN],
}

impl ActiveKeyExchange for X25519Client {
    fn complete(self: Box<Self>, peer: &[u8]) -> Result<SharedSecret, Error> {
        let shared = x25519_shared(&self.private, peer)?;
        Ok(SharedSecret::from(&shared[..]))
    }

    fn pub_key(&self) -> &[u8] {
        &self.public
    }

    fn group(&self) -> NamedGroup {
        NamedGroup::X25519
    }
}
