// SPDX-License-Identifier: MPL-2.0
//! ML-KEM-768 (FIPS 203, parameter set ML-KEM-768, NIST category 3).
//!
//! The private key is the 64-byte seed `d ‖ z` (FIPS 203 §7.1); the expanded
//! 2400-byte decapsulation key is derived from it on each use and never
//! accepted as input.

use ml_kem::kem::{Decapsulate, KeyExport};
use ml_kem::{B32, DecapsulationKey768, EncapsulationKey768, Seed, ml_kem_768};

use zeroize::Zeroize;

use crate::{Entropy, Error, Secret};

/// The private key: `d ‖ z`, 32 bytes each.
pub const SEED_LEN: usize = 64;
/// The encapsulation (public) key: `ByteEncode12(t̂) ‖ ρ`.
pub const ENCAPSULATION_KEY_LEN: usize = 1184;
/// The ciphertext: `ByteEncode10(Compress10(u)) ‖ ByteEncode4(Compress4(v))`.
pub const CIPHERTEXT_LEN: usize = 1088;
/// The shared secret.
pub const SHARED_SECRET_LEN: usize = 32;

/// The most stack any operation here uses, with headroom, in an optimised
/// build. It fits the 64 KiB userland main stack. Measured on an x86-64 host
/// (`tools/pq-logic-tests`, `stack`): 28 to 37 KiB. An unoptimised build of
/// this crate or its backend needs about 80 KiB and does not fit; the
/// workspace's dev profile optimises them for that reason.
pub const STACK_BYTES: usize = 48 * 1024;

/// Generate a key pair. Reads 64 bytes from `entropy`: `d`, then `z`.
pub fn keygen(
    entropy: &mut dyn Entropy,
) -> Result<(Secret<SEED_LEN>, [u8; ENCAPSULATION_KEY_LEN]), Error> {
    let mut seed = Secret::<SEED_LEN>::zeroed();
    entropy.fill(seed.as_mut())?;
    let ek = encapsulation_key(&seed);
    Ok((seed, ek))
}

/// The encapsulation key that belongs to a seed.
pub fn encapsulation_key(seed: &Secret<SEED_LEN>) -> [u8; ENCAPSULATION_KEY_LEN] {
    let dk = decapsulation_key(seed);
    let mut out = [0u8; ENCAPSULATION_KEY_LEN];
    out.copy_from_slice(dk.encapsulation_key().to_bytes().as_slice());
    out
}

/// Encapsulate to `encapsulation_key`. Reads 32 bytes from `entropy`.
///
/// Returns the ciphertext to send and the shared secret. The key is checked
/// first (length, then the FIPS 203 §7.2 modulus check).
pub fn encapsulate(
    encapsulation_key: &[u8],
    entropy: &mut dyn Entropy,
) -> Result<([u8; CIPHERTEXT_LEN], Secret<SHARED_SECRET_LEN>), Error> {
    let ek = parse_encapsulation_key(encapsulation_key)?;
    let mut m = Secret::<32>::zeroed();
    entropy.fill(m.as_mut())?;
    let m_ref: &B32 = m.as_bytes().into();
    let (c, k) = ek.encapsulate_deterministic(m_ref);
    let mut ciphertext = [0u8; CIPHERTEXT_LEN];
    ciphertext.copy_from_slice(c.as_slice());
    // Copied into place; `k` is the backend's value and is not ours to wipe.
    Ok((ciphertext, Secret::copy_from(k.as_ref())))
}

/// Check an encapsulation key without using it: the length, then that every
/// coefficient is below the modulus.
pub fn check_encapsulation_key(encapsulation_key: &[u8]) -> Result<(), Error> {
    parse_encapsulation_key(encapsulation_key).map(|_| ())
}

/// Decapsulate `ciphertext` with the private seed.
///
/// A ciphertext of the right length always yields a secret: for one that was
/// altered it is the pseudo-random "implicit rejection" value, which the
/// caller cannot and must not tell apart from a real one. Only a wrong length
/// is an error.
pub fn decapsulate(
    seed: &Secret<SEED_LEN>,
    ciphertext: &[u8],
) -> Result<Secret<SHARED_SECRET_LEN>, Error> {
    let c: &ml_kem_768::Ciphertext = ciphertext.try_into().map_err(|_| Error::InvalidLength)?;
    let dk = decapsulation_key(seed);
    let k = dk.decapsulate(c);
    Ok(Secret::copy_from(k.as_ref()))
}

fn decapsulation_key(seed: &Secret<SEED_LEN>) -> DecapsulationKey768 {
    // The backend takes the seed by value and does not wipe its copy
    // (relay 524, note 1a). Hand it a copy this function owns and wipe that
    // afterwards. This is best effort: the compiler may still pass the
    // backend a temporary of its own. The backend's other temporaries can't
    // be reached from here at all.
    let mut copy: Seed = (*seed.as_bytes()).into();
    let key = DecapsulationKey768::from_seed(copy);
    copy.as_mut_slice().zeroize();
    key
}

fn parse_encapsulation_key(bytes: &[u8]) -> Result<EncapsulationKey768, Error> {
    let key = bytes.try_into().map_err(|_| Error::InvalidLength)?;
    EncapsulationKey768::new(key).map_err(|_| Error::InvalidKey)
}
