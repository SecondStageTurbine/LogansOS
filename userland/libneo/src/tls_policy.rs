// SPDX-License-Identifier: MPL-2.0
//! The one place TLS choices are made (OT-129 rung 1).
//!
//! Every TLS configuration in the system is built here: which key-exchange
//! groups are offered and in what order, which cipher suites, which protocol
//! versions, how the server's certificate is verified and against which
//! clock. `libneo::tls` and the fetch broker each call [`client_config`] and
//! add only what belongs to their record layer. Neither names a group, a
//! suite, a version, a verifier or a clock itself; a test reads their source
//! and fails if one does.
//!
//! Two rules hold for every caller:
//!
//! - A [`Policy`] is made only by [`Policy::browsing`] or [`Policy::strict`]
//!   and cannot be changed afterwards, so a caller cannot weaken one it was
//!   handed.
//! - Nothing here takes a failed connection and returns a weaker
//!   configuration. A server that cannot meet the policy is an error for the
//!   caller to report, never a reason to retry with less.
//!
//! This rung (1.1) moves the existing choices here unchanged. The hybrid
//! group (X25519 with ML-KEM-768) comes in rung 1.2; until it does,
//! [`Profile::Strict`] has no group it accepts and [`client_config`] refuses
//! to build one.

extern crate alloc;

use alloc::sync::Arc;
use alloc::vec;
use core::time::Duration;

use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, UnixTime};
use rustls::time_provider::TimeProvider;
use rustls::{ClientConfig, RootCertStore, SupportedProtocolVersion};

/// How much a connection must be protected against a future quantum
/// computer recording it today.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Profile {
    /// General browsing: the strongest group both sides have. A server
    /// without the hybrid group still connects, and the connection is
    /// reported as classical.
    Browsing,
    /// Endpoints we control: the hybrid group and TLS 1.3 or nothing.
    Strict,
}

/// Who runs the record layer after the handshake. It bounds the suites and
/// versions a configuration may offer; it is a fact about the caller, not a
/// policy choice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecordLayer {
    /// The kernel (`sys_net_tcp_enable_tls`): TLS 1.3 with
    /// ChaCha20-Poly1305 only.
    Kernel,
    /// rustls in user space: every suite the provider has, and TLS 1.2 where
    /// the `tls12` feature is on.
    UserSpace,
}

/// What a caller asks for. Its fields are private and it has no setters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Policy {
    profile: Profile,
    record_layer: RecordLayer,
}

impl Policy {
    pub const fn browsing(record_layer: RecordLayer) -> Self {
        Self {
            profile: Profile::Browsing,
            record_layer,
        }
    }

    pub const fn strict(record_layer: RecordLayer) -> Self {
        Self {
            profile: Profile::Strict,
            record_layer,
        }
    }

    pub const fn profile(&self) -> Profile {
        self.profile
    }

    pub const fn record_layer(&self) -> RecordLayer {
        self.record_layer
    }
}

/// Why no configuration was built.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PolicyError {
    /// This build has no key-exchange group the strict profile accepts.
    StrictUnavailable,
    /// A root certificate could not be read.
    BadRoot,
    /// rustls refused the combination of provider and versions.
    Refused,
}

/// The cryptography provider for `policy`: its suites and its key-exchange
/// groups, in the order they are offered.
pub fn provider(policy: &Policy) -> Result<Arc<CryptoProvider>, PolicyError> {
    shape(policy, rustls_rustcrypto::provider()).map(Arc::new)
}

/// Apply `policy` to a provider. Every build passes the real provider (see
/// [`provider`]); the argument exists so a host test can pass one whose
/// random source is fixed. It is not exported from libneo.
pub(crate) fn shape(
    policy: &Policy,
    mut base: CryptoProvider,
) -> Result<CryptoProvider, PolicyError> {
    if policy.record_layer == RecordLayer::Kernel {
        base.cipher_suites
            .retain(|suite| suite.suite() == rustls::CipherSuite::TLS13_CHACHA20_POLY1305_SHA256);
    }
    match policy.profile {
        // The provider's own groups, in its own order: X25519, P-256, P-384.
        Profile::Browsing => {}
        // Strict accepts only the hybrid group, which this build lacks.
        Profile::Strict => return Err(PolicyError::StrictUnavailable),
    }
    // A record layer and a profile with no suite in common offer nothing.
    if base.cipher_suites.is_empty() || base.kx_groups.is_empty() {
        return Err(PolicyError::Refused);
    }
    Ok(base)
}

static TLS13_ONLY: [&SupportedProtocolVersion; 1] = [&rustls::version::TLS13];
#[cfg(feature = "tls12")]
static TLS13_THEN_TLS12: [&SupportedProtocolVersion; 2] =
    [&rustls::version::TLS13, &rustls::version::TLS12];

/// The protocol versions `policy` offers.
pub fn versions(policy: &Policy) -> &'static [&'static SupportedProtocolVersion] {
    match (policy.profile, policy.record_layer) {
        #[cfg(feature = "tls12")]
        (Profile::Browsing, RecordLayer::UserSpace) => &TLS13_THEN_TLS12,
        _ => &TLS13_ONLY,
    }
}

/// The clock certificate validity is checked against.
///
/// Today it is one fixed date, the hermetic fixtures' window. The trust
/// store rung replaces the body of this function with a confirmed clock;
/// every configuration gets its clock from here and from nowhere else.
pub fn clock() -> Arc<dyn TimeProvider> {
    Arc::new(FixedTime)
}

const FIXED_TIME_2026_05_30: u64 = 1_780_185_600;

#[derive(Debug)]
struct FixedTime;

impl TimeProvider for FixedTime {
    fn current_time(&self) -> Option<UnixTime> {
        Some(UnixTime::since_unix_epoch(Duration::from_secs(
            FIXED_TIME_2026_05_30,
        )))
    }
}

/// A client configuration for `policy` that verifies the server against
/// `roots` (DER certificates).
///
/// This function is also the certificate verifier's seam: it is the only
/// place a verifier is chosen. Today that is rustls's WebPKI verifier over
/// exactly `roots`, with no revocation data. A verifier that knows distrust
/// dates, constraints or a new kind of certificate replaces it here, and no
/// caller changes.
///
/// The caller sets what belongs to its record layer on the result (ALPN is
/// set here; secret extraction is the kernel record layer's).
pub fn client_config(policy: &Policy, roots: &[&[u8]]) -> Result<ClientConfig, PolicyError> {
    client_config_from(provider(policy)?, policy, roots)
}

/// [`client_config`] over a provider already shaped for `policy`. Not
/// exported from libneo; see [`shape`].
pub(crate) fn client_config_from(
    provider: Arc<CryptoProvider>,
    policy: &Policy,
    roots: &[&[u8]],
) -> Result<ClientConfig, PolicyError> {
    let mut store = RootCertStore::empty();
    for root in roots {
        store
            .add(CertificateDer::from(*root))
            .map_err(|_| PolicyError::BadRoot)?;
    }
    let mut config = ClientConfig::builder_with_details(provider, clock())
        .with_protocol_versions(versions(policy))
        .map_err(|_| PolicyError::Refused)?
        .with_root_certificates(store)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}
