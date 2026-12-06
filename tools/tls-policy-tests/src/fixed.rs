// SPDX-License-Identifier: MPL-2.0
//! A provider whose random bytes are fixed, for comparing ClientHellos byte
//! for byte. Test-only: nothing here is linked into an image.
//!
//! rustls draws its ClientHello random, session id and extension-order seed
//! from the provider's `secure_random`. The X25519 private key is a separate
//! draw inside the provider's group (through `OsRng`), so the group is
//! replaced as well, by one that uses a fixed private key and the real
//! X25519 arithmetic.

use std::sync::{Mutex, MutexGuard};

use rustls::crypto::{
    ActiveKeyExchange, CryptoProvider, GetRandomFailed, SecureRandom, SharedSecret,
    SupportedKxGroup,
};
use rustls::{Error, NamedGroup, PeerMisbehaved};

/// A counter-driven byte stream. Not random: every capture that starts from
/// [`Capture::begin`] sees the same bytes.
#[derive(Debug)]
struct Stream(Mutex<u64>);

static STREAM: Stream = Stream(Mutex::new(0));
static ONE_CAPTURE_AT_A_TIME: Mutex<()> = Mutex::new(());

impl SecureRandom for Stream {
    fn fill(&self, buf: &mut [u8]) -> Result<(), GetRandomFailed> {
        let mut state = self.0.lock().unwrap();
        for byte in buf {
            // SplitMix64, one output byte per step.
            *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = *state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            *byte = (z ^ (z >> 31)) as u8;
        }
        Ok(())
    }
}

/// Holds the fixed stream for one capture. Tests run on several threads; the
/// stream is shared, so captures take turns.
pub struct Capture(#[allow(dead_code)] MutexGuard<'static, ()>);

impl Capture {
    /// Rewind the stream and hold it until the value is dropped.
    pub fn begin() -> Self {
        let guard = ONE_CAPTURE_AT_A_TIME
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *STREAM.0.lock().unwrap() = 0;
        Self(guard)
    }
}

/// X25519 with a fixed private key (the clamping is the function's own).
#[derive(Debug)]
struct FixedX25519;

const PRIVATE_KEY: [u8; 32] = [0x42; 32];

struct FixedExchange {
    public: [u8; 32],
}

impl SupportedKxGroup for FixedX25519 {
    fn name(&self) -> NamedGroup {
        NamedGroup::X25519
    }

    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        Ok(Box::new(FixedExchange {
            public: x25519_dalek::x25519(PRIVATE_KEY, x25519_dalek::X25519_BASEPOINT_BYTES),
        }))
    }
}

impl ActiveKeyExchange for FixedExchange {
    fn complete(self: Box<Self>, peer: &[u8]) -> Result<SharedSecret, Error> {
        let peer: [u8; 32] = peer
            .try_into()
            .map_err(|_| Error::from(PeerMisbehaved::InvalidKeyShare))?;
        Ok(SharedSecret::from(
            &x25519_dalek::x25519(PRIVATE_KEY, peer)[..],
        ))
    }

    fn pub_key(&self) -> &[u8] {
        &self.public
    }

    fn group(&self) -> NamedGroup {
        NamedGroup::X25519
    }
}

static FIXED_X25519: FixedX25519 = FixedX25519;

/// The real provider with its two sources of randomness fixed. Suites,
/// groups (and their order), signature algorithms and everything else are
/// the provider's own.
pub fn provider() -> CryptoProvider {
    let mut provider = rustls_rustcrypto::provider();
    provider.secure_random = &STREAM;
    for group in &mut provider.kx_groups {
        if group.name() == NamedGroup::X25519 {
            *group = &FIXED_X25519;
        }
    }
    provider
}
