// SPDX-License-Identifier: MPL-2.0
//! ML-DSA-87 (FIPS 204, parameter set ML-DSA-87, NIST category 5).
//!
//! This is the external "pure" interface (FIPS 204 Algorithms 2 and 3): the
//! message is signed as given, with a context string of at most 255 bytes.
//! The pre-hash variant (HashML-DSA) is not offered.
//!
//! The private key is the 32-byte seed `ξ` (FIPS 204 §6.1); the expanded
//! 4896-byte key is derived from it on each use and never accepted as input.

use ml_dsa::{EncodedSignature, EncodedVerifyingKey, MlDsa87, Seed, Signature, SigningKey};
use ml_dsa::{VerifyingKey, signature::Keypair};
use rand_core::{TryCryptoRng, TryRng};

use crate::{Entropy, Error, Secret};

/// The private key: the seed `ξ`.
pub const SEED_LEN: usize = 32;
/// The verification (public) key: `ρ ‖ SimpleBitPack(t1, 10 bits)`.
pub const VERIFYING_KEY_LEN: usize = 2592;
/// The signature: `c̃ ‖ BitPack(z, 20 bits) ‖ HintBitPack(h)`.
pub const SIGNATURE_LEN: usize = 4627;
/// The longest context string.
pub const MAX_CONTEXT_LEN: usize = 255;
/// Random bytes one hedged signature consumes (`rnd`, FIPS 204 Algorithm 2).
pub const SIGNING_RANDOMNESS_LEN: usize = 32;

/// The stack key generation and signing need, in an optimised build.
/// **It is larger than the 64 KiB userland main stack.** Measured on an
/// x86-64 host (`tools/pq-logic-tests`, `stack`): about 205 to 220 KiB. The
/// backend keeps its largest values on the heap; this is what remains on the
/// stack.
pub const STACK_BYTES: usize = 320 * 1024;
/// The stack verification needs. Measured: about 75 to 105 KiB, so it does
/// not fit the main stack either.
pub const STACK_BYTES_VERIFY: usize = 160 * 1024;

/// Where the calling thread's stack ends. Every operation in this module
/// takes one and refuses to start, with [`Error::StackTooSmall`], unless the
/// stack still has the operation's budget below the current frame. A caller
/// can't forget the requirement: without the bounds there is nothing to call.
///
/// The check is only as good as the bounds. Build them from what the kernel
/// reports for the *current* thread (its lowest mapped stack address), or, on
/// a thread just created with a known stack size, from that size.
#[derive(Clone, Copy, Debug)]
pub struct StackBounds {
    lowest: usize,
}

impl StackBounds {
    /// The lowest usable address of the calling thread's stack (stacks grow
    /// downwards: the stack is exhausted when it reaches this address).
    pub const fn from_lowest_address(lowest: usize) -> Self {
        Self { lowest }
    }

    /// For a caller that knows how much stack is left below the point of this
    /// call, for example at the top of a thread it created with a known size.
    #[inline(never)]
    pub fn with_remaining(bytes: usize) -> Self {
        Self {
            lowest: here().saturating_sub(bytes),
        }
    }

    /// The stack left below the current frame, in bytes.
    #[inline(never)]
    pub fn remaining(&self) -> usize {
        here().saturating_sub(self.lowest)
    }

    fn require(&self, bytes: usize) -> Result<(), Error> {
        if self.remaining() >= bytes {
            Ok(())
        } else {
            Err(Error::StackTooSmall)
        }
    }
}

/// An address inside the current stack frame.
#[inline(never)]
fn here() -> usize {
    let marker = 0u8;
    core::hint::black_box(&raw const marker) as usize
}

/// How a signature gets its per-signature randomness.
pub enum Hedge<'a> {
    /// The default (FIPS 204 "hedged"): 32 fresh random bytes are mixed in.
    /// A failing source fails the signature; it never falls back to
    /// [`Hedge::Deterministic`].
    Random(&'a mut dyn Entropy),
    /// The deterministic variant: the same key, message and context always
    /// give the same signature. For reproducible release signing.
    Deterministic,
}

/// Generate a key pair. Reads 32 bytes from `entropy`.
pub fn keygen(
    stack: StackBounds,
    entropy: &mut dyn Entropy,
) -> Result<(Secret<SEED_LEN>, [u8; VERIFYING_KEY_LEN]), Error> {
    stack.require(STACK_BYTES)?;
    let mut seed = Secret::<SEED_LEN>::zeroed();
    entropy.fill(seed.as_mut())?;
    let vk = verifying_key_unchecked(&seed);
    Ok((seed, vk))
}

/// The verification key that belongs to a seed.
pub fn verifying_key(
    stack: StackBounds,
    seed: &Secret<SEED_LEN>,
) -> Result<[u8; VERIFYING_KEY_LEN], Error> {
    stack.require(STACK_BYTES)?;
    Ok(verifying_key_unchecked(seed))
}

// The workers below are never inlined into their checked entry points: the
// stack check has to run in a small frame, before the large one exists.

#[inline(never)]
fn verifying_key_unchecked(seed: &Secret<SEED_LEN>) -> [u8; VERIFYING_KEY_LEN] {
    let sk = signing_key(seed);
    let mut out = [0u8; VERIFYING_KEY_LEN];
    out.copy_from_slice(sk.verifying_key().encode().as_slice());
    out
}

/// Sign `message` under `context`.
pub fn sign(
    stack: StackBounds,
    seed: &Secret<SEED_LEN>,
    message: &[u8],
    context: &[u8],
    hedge: Hedge<'_>,
) -> Result<[u8; SIGNATURE_LEN], Error> {
    stack.require(STACK_BYTES)?;
    if context.len() > MAX_CONTEXT_LEN {
        return Err(Error::ContextTooLong);
    }
    sign_unchecked(seed, message, context, hedge)
}

#[inline(never)]
fn sign_unchecked(
    seed: &Secret<SEED_LEN>,
    message: &[u8],
    context: &[u8],
    hedge: Hedge<'_>,
) -> Result<[u8; SIGNATURE_LEN], Error> {
    let sk = signing_key(seed);
    let key = sk.expanded_key();
    let signature = match hedge {
        Hedge::Deterministic => key
            .sign_deterministic(message, context)
            .map_err(|_| Error::SigningFailed)?,
        Hedge::Random(entropy) => {
            let mut rng = EntropyRng {
                entropy,
                failed: false,
                drawn: 0,
            };
            let result = key.sign_randomized(message, context, &mut rng);
            if rng.failed {
                return Err(Error::Entropy);
            }
            // A hedged signature that drew no randomness would be a
            // deterministic one handed back under the wrong name.
            if rng.drawn != SIGNING_RANDOMNESS_LEN {
                return Err(Error::SigningFailed);
            }
            result.map_err(|_| Error::SigningFailed)?
        }
    };
    let mut out = [0u8; SIGNATURE_LEN];
    out.copy_from_slice(signature.encode().as_slice());
    Ok(out)
}

/// Verify `signature` over `message` and `context` under `verifying_key`.
///
/// `Ok(())` means the signature is valid. A malformed signature (wrong hint
/// encoding, a coefficient out of range) and a well-formed one that does not
/// verify both give [`Error::InvalidSignature`].
pub fn verify(
    stack: StackBounds,
    verifying_key: &[u8],
    message: &[u8],
    context: &[u8],
    signature: &[u8],
) -> Result<(), Error> {
    stack.require(STACK_BYTES_VERIFY)?;
    let vk: &EncodedVerifyingKey<MlDsa87> =
        verifying_key.try_into().map_err(|_| Error::InvalidLength)?;
    let sig: &EncodedSignature<MlDsa87> = signature.try_into().map_err(|_| Error::InvalidLength)?;
    if context.len() > MAX_CONTEXT_LEN {
        return Err(Error::ContextTooLong);
    }
    verify_unchecked(vk, message, context, sig)
}

#[inline(never)]
fn verify_unchecked(
    vk: &EncodedVerifyingKey<MlDsa87>,
    message: &[u8],
    context: &[u8],
    sig: &EncodedSignature<MlDsa87>,
) -> Result<(), Error> {
    let sig = Signature::<MlDsa87>::decode(sig).ok_or(Error::InvalidSignature)?;
    let vk = VerifyingKey::<MlDsa87>::decode(vk);
    if vk.verify_with_context(message, context, &sig) {
        Ok(())
    } else {
        Err(Error::InvalidSignature)
    }
}

fn signing_key(seed: &Secret<SEED_LEN>) -> SigningKey<MlDsa87> {
    let seed_ref: &Seed = seed.as_bytes().into();
    SigningKey::<MlDsa87>::from_seed(seed_ref)
}

/// Presents the caller's [`Entropy`] to the backend, and records whether it
/// failed and how many bytes were taken.
struct EntropyRng<'a> {
    entropy: &'a mut dyn Entropy,
    failed: bool,
    drawn: usize,
}

#[derive(Debug)]
struct EntropyRngError;

impl core::fmt::Display for EntropyRngError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("the random source failed")
    }
}

impl core::error::Error for EntropyRngError {}

impl TryRng for EntropyRng<'_> {
    type Error = EntropyRngError;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut bytes = [0u8; 4];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut bytes = [0u8; 8];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        if self.failed {
            return Err(EntropyRngError);
        }
        match self.entropy.fill(dst) {
            Ok(()) => {
                self.drawn += dst.len();
                Ok(())
            }
            Err(_) => {
                self.failed = true;
                Err(EntropyRngError)
            }
        }
    }
}

impl TryCryptoRng for EntropyRng<'_> {}
