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
//! What is offered, by build and profile (the plan's section 13.3):
//!
//! | `tls-hybrid` | Profile | Groups, in order | Versions |
//! |---|---|---|---|
//! | off | Browsing | X25519, P-256, P-384 (the provider's) | as the record layer allows |
//! | off | Strict | none: [`PolicyError::StrictUnavailable`] | none |
//! | on | Browsing | X25519MLKEM768, X25519, P-256, P-384 | as the record layer allows |
//! | on | Strict | X25519MLKEM768 only | TLS 1.3 only |
//!
//! With the feature off this is rung 1.1: the existing choices, unchanged.
//! With it on, X25519 is `tls_hybrid`'s group, not the provider's: it draws
//! through a source that can fail instead of one that panics, and it refuses
//! an all-zero result.

extern crate alloc;

use alloc::sync::Arc;
use alloc::vec;
use core::time::Duration;

use rustls::crypto::CryptoProvider;
#[cfg(feature = "tls-hybrid")]
use rustls::crypto::SupportedKxGroup;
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

/// What protects a finished handshake's key exchange against a recording
/// kept for a future quantum computer. A caller shows this; it never acts on
/// it by retrying with less.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyExchange {
    /// X25519MLKEM768: both halves would have to be broken.
    Hybrid,
    /// A classical group alone. Allowed in [`Profile::Browsing`] only, and
    /// reported to the user as classical.
    Classical,
}

/// Classify the group a connection agreed (rustls's
/// `negotiated_key_exchange_group().map(|g| g.name())`). `None` when no
/// handshake has finished.
pub fn key_exchange(group: Option<rustls::NamedGroup>) -> Option<KeyExchange> {
    group.map(|group| match group {
        rustls::NamedGroup::X25519MLKEM768 => KeyExchange::Hybrid,
        _ => KeyExchange::Classical,
    })
}

/// Why no configuration was built.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PolicyError {
    /// This build has no key-exchange group the strict profile accepts
    /// (`tls-hybrid` is off).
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
pub(crate) fn shape(policy: &Policy, base: CryptoProvider) -> Result<CryptoProvider, PolicyError> {
    #[cfg(feature = "tls-hybrid")]
    {
        shape_with(policy, base, &OS_GROUPS)
    }
    #[cfg(not(feature = "tls-hybrid"))]
    {
        shape_classical(policy, base)
    }
}

/// The two groups `tls_hybrid` supplies. A product build has exactly one
/// pair, [`OS_GROUPS`], over the system's random source; a host test passes
/// a pair over a scripted source.
#[cfg(feature = "tls-hybrid")]
pub(crate) struct HybridGroups {
    pub(crate) hybrid: &'static dyn SupportedKxGroup,
    pub(crate) x25519: &'static dyn SupportedKxGroup,
}

#[cfg(feature = "tls-hybrid")]
fn os_fill(out: &mut [u8]) -> Result<(), pq_core::EntropyError> {
    getrandom::getrandom(out).map_err(|_| pq_core::EntropyError)
}

#[cfg(feature = "tls-hybrid")]
static OS_HYBRID: crate::tls_hybrid::HybridGroup = crate::tls_hybrid::HybridGroup::new(os_fill);
#[cfg(feature = "tls-hybrid")]
static OS_X25519: crate::tls_hybrid::X25519Group = crate::tls_hybrid::X25519Group::new(os_fill);
#[cfg(feature = "tls-hybrid")]
static OS_GROUPS: HybridGroups = HybridGroups {
    hybrid: &OS_HYBRID,
    x25519: &OS_X25519,
};

/// [`shape`] with the hybrid feature on, over `groups`.
#[cfg(feature = "tls-hybrid")]
pub(crate) fn shape_with(
    policy: &Policy,
    mut base: CryptoProvider,
    groups: &HybridGroups,
) -> Result<CryptoProvider, PolicyError> {
    restrict_suites(policy, &mut base);
    match policy.profile {
        // The hybrid group first, then the classical ones in the provider's
        // order, with the provider's X25519 replaced by ours.
        Profile::Browsing => {
            let mut offered = vec![groups.hybrid];
            for group in &base.kx_groups {
                offered.push(if group.name() == rustls::NamedGroup::X25519 {
                    groups.x25519
                } else {
                    *group
                });
            }
            base.kx_groups = offered;
        }
        // Nothing classical is configured, so nothing classical can be
        // offered, sent as a second share, or agreed after a retry request.
        Profile::Strict => base.kx_groups = vec![groups.hybrid],
    }
    non_empty(base)
}

#[cfg(not(feature = "tls-hybrid"))]
fn shape_classical(
    policy: &Policy,
    mut base: CryptoProvider,
) -> Result<CryptoProvider, PolicyError> {
    restrict_suites(policy, &mut base);
    match policy.profile {
        // The provider's own groups, in its own order: X25519, P-256, P-384.
        Profile::Browsing => {}
        // Strict accepts only the hybrid group, which this build lacks.
        Profile::Strict => return Err(PolicyError::StrictUnavailable),
    }
    non_empty(base)
}

fn restrict_suites(policy: &Policy, base: &mut CryptoProvider) {
    if policy.record_layer == RecordLayer::Kernel {
        base.cipher_suites
            .retain(|suite| suite.suite() == rustls::CipherSuite::TLS13_CHACHA20_POLY1305_SHA256);
    }
    // rustls lists every configured suite in the ClientHello, whatever the
    // versions offered. Strict is TLS 1.3 only, so it lists no TLS 1.2 suite.
    if policy.profile == Profile::Strict {
        base.cipher_suites
            .retain(|suite| matches!(suite, rustls::SupportedCipherSuite::Tls13(_)));
    }
}

/// A record layer and a profile with no suite in common offer nothing.
fn non_empty(base: CryptoProvider) -> Result<CryptoProvider, PolicyError> {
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
