// SPDX-License-Identifier: MPL-2.0
//! Post-quantum primitives for userland, behind one narrow interface
//! (OT-129 rung 0b).
//!
//! - [`mlkem768`]: ML-KEM-768 (FIPS 203) key generation, encapsulation and
//!   decapsulation.
//! - [`mldsa87`]: ML-DSA-87 (FIPS 204) key generation, signing and
//!   verification, the external "pure" interface with a context string.
//! - [`suite`]: the algorithm identifiers and the version field every later
//!   stored or sent format carries. Always built; it has no dependency.
//!
//! Rules this crate keeps:
//! - **No hand-written primitive.** The arithmetic is the pinned backend's
//!   (see `crypto-inventory.toml`). Callers never name it: every argument and
//!   result here is a byte array or one of this crate's own types.
//! - **Randomness is passed in.** Nothing here reads a random source. Every
//!   operation that needs random bytes takes an [`Entropy`]; when it fails
//!   the operation returns [`Error::Entropy`] and produces no output. There
//!   is no fallback.
//! - **Private keys are seeds.** The expanded private-key encodings are not
//!   accepted: the backend does not validate an expanded ML-DSA key.
//! - **`pq` is off by default** and no image enables it yet.
//!
//! ML-DSA-87 needs far more stack than the 64 KiB a userland main thread has.
//! Every [`mldsa87`] operation therefore takes the calling thread's
//! [`mldsa87::StackBounds`] and returns [`Error::StackTooSmall`], before
//! computing anything, when too little stack is left.

#![no_std]
#![forbid(unsafe_code)]

pub mod suite;

#[cfg(feature = "pq")]
pub mod mldsa87;
#[cfg(feature = "pq")]
pub mod mlkem768;

#[cfg(feature = "pq")]
mod secret;
#[cfg(feature = "pq")]
pub use secret::Secret;

/// Why an operation produced nothing.
#[cfg(feature = "pq")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// The caller's random source failed. Nothing was generated.
    Entropy,
    /// A key, ciphertext or signature has the wrong length.
    InvalidLength,
    /// An encapsulation key is not a canonical encoding (FIPS 203 §7.2).
    InvalidKey,
    /// The signature is malformed or does not verify. The two are not told
    /// apart.
    InvalidSignature,
    /// A signing context longer than 255 bytes.
    ContextTooLong,
    /// Signing found no valid signature within the backend's attempt bound,
    /// or did not consume the randomness it was given.
    SigningFailed,
    /// The calling thread has less stack left than the operation needs.
    /// Nothing was computed. See [`mldsa87::StackBounds`].
    StackTooSmall,
}

/// The caller's random source failed.
#[cfg(feature = "pq")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EntropyError;

/// A source of random bytes, supplied by the caller.
///
/// `fill` either fills all of `out` with fresh random bytes or returns an
/// error. An implementation must never return `Ok` after a partial or
/// predictable fill.
#[cfg(feature = "pq")]
pub trait Entropy {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), EntropyError>;
}

#[cfg(feature = "pq")]
impl From<EntropyError> for Error {
    fn from(_: EntropyError) -> Self {
        Error::Entropy
    }
}
