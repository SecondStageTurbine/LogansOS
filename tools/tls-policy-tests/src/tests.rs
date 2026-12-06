// SPDX-License-Identifier: MPL-2.0
use std::sync::Arc;
use std::time::Duration;

use crate::tls_policy::{self, Policy, PolicyError, Profile, RecordLayer};
use rustls::pki_types::{CertificateDer, UnixTime};
use rustls::time_provider::TimeProvider;
use rustls::{ClientConfig, RootCertStore};

use crate::hello::{self, Hello};

// `libneo::tls`'s fixture, read from the same files.
const PHASE4_TEST_HOST: &str = "phase4.test";
const PHASE4_TEST_ROOTS: &[&[u8]] = &[include_bytes!(
    "../../../userland/libneo/fixtures/phase4.test.root.der"
)];

// ---- The configurations as they were before `tls_policy` existed ----------
//
// These two functions are frozen copies of `libneo::tls::client_config` and
// the fetch broker's `config` at 922612e97, the commit before rung 1.1. They
// are the kill-switch reference: rung 1.1 moves the choices and must change
// nothing a server can see. Do not "tidy" them to call `tls_policy`.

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

fn roots() -> RootCertStore {
    let mut store = RootCertStore::empty();
    for root in PHASE4_TEST_ROOTS {
        store.add(CertificateDer::from(*root)).unwrap();
    }
    store
}

fn libneo_config_before() -> ClientConfig {
    let mut provider = rustls_rustcrypto::provider();
    provider.cipher_suites = vec![rustls_rustcrypto::TLS13_CHACHA20_POLY1305_SHA256];
    let mut config = ClientConfig::builder_with_details(Arc::new(provider), Arc::new(FixedTime))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_root_certificates(roots())
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    config.enable_secret_extraction = true;
    config
}

#[cfg(feature = "tls12")]
fn broker_config_before() -> ClientConfig {
    let provider = Arc::new(rustls_rustcrypto::provider());
    let mut config = ClientConfig::builder_with_details(provider, Arc::new(FixedTime))
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .unwrap()
        .with_root_certificates(roots())
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    config
}

fn hello_of(config: ClientConfig) -> Hello {
    hello::of(config, PHASE4_TEST_HOST)
}

const KERNEL: Policy = Policy::browsing(RecordLayer::Kernel);
const USER: Policy = Policy::browsing(RecordLayer::UserSpace);

/// The kill-switch for rung 1.1: what each configuration puts on the wire is
/// what it put there before, apart from the bytes that are random.
#[test]
fn both_configurations_send_the_hello_they_sent_before() {
    let kernel = tls_policy::client_config(&KERNEL, PHASE4_TEST_ROOTS).unwrap();
    assert_eq!(hello_of(kernel), hello_of(libneo_config_before()));

    #[cfg(feature = "tls12")]
    {
        let user = tls_policy::client_config(&USER, PHASE4_TEST_ROOTS).unwrap();
        assert_eq!(hello_of(user), hello_of(broker_config_before()));
    }
}

/// The comparison above has teeth: the two shapes differ from each other,
/// and the parser sees the fields a policy sets.
#[cfg(feature = "tls12")]
#[test]
fn the_hello_comparison_can_tell_configurations_apart() {
    let kernel = hello_of(libneo_config_before());
    let user = hello_of(broker_config_before());
    assert_ne!(kernel, user);

    // ChaCha20-Poly1305 only, against every suite the provider has.
    assert_eq!(
        kernel.cipher_suites,
        [0x1303],
        "TLS_CHACHA20_POLY1305_SHA256"
    );
    assert!(user.cipher_suites.len() > kernel.cipher_suites.len());
    // One X25519 share (group 0x001d, 32 bytes) in both, today.
    assert_eq!(kernel.key_shares, [(0x001d, 32)]);
    assert_eq!(user.key_shares, [(0x001d, 32)]);
    // supported_versions (43) lists 1.3 alone, or 1.3 then 1.2.
    let versions = |h: &Hello| {
        h.extensions
            .iter()
            .find(|(kind, _)| *kind == 43)
            .map(|(_, body)| body.clone())
            .unwrap()
    };
    assert_eq!(versions(&kernel), [2, 0x03, 0x04]);
    assert_eq!(versions(&user), [4, 0x03, 0x04, 0x03, 0x03]);
    // supported_groups (10): X25519, P-256, P-384, in that order.
    let groups = |h: &Hello| {
        h.extensions
            .iter()
            .find(|(kind, _)| *kind == 10)
            .map(|(_, body)| body.clone())
            .unwrap()
    };
    assert_eq!(groups(&kernel), [0, 6, 0x00, 0x1d, 0x00, 0x17, 0x00, 0x18]);
    assert_eq!(groups(&user), groups(&kernel));

    // A changed group order is seen.
    let mut reordered = rustls_rustcrypto::provider();
    reordered.kx_groups.reverse();
    let config = ClientConfig::builder_with_details(Arc::new(reordered), Arc::new(FixedTime))
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .unwrap()
        .with_root_certificates(roots())
        .with_no_client_auth();
    assert_ne!(groups(&hello_of(config)), groups(&user));
}

#[test]
fn the_parts_a_configuration_does_not_put_on_the_wire() {
    // Versions.
    let names = |policy: &Policy| -> Vec<rustls::ProtocolVersion> {
        tls_policy::versions(policy)
            .iter()
            .map(|v| v.version)
            .collect()
    };
    assert_eq!(names(&KERNEL), [rustls::ProtocolVersion::TLSv1_3]);
    #[cfg(feature = "tls12")]
    assert_eq!(
        names(&USER),
        [
            rustls::ProtocolVersion::TLSv1_3,
            rustls::ProtocolVersion::TLSv1_2
        ]
    );
    // Without the feature, user space offers 1.3 alone.
    #[cfg(not(feature = "tls12"))]
    assert_eq!(names(&USER), [rustls::ProtocolVersion::TLSv1_3]);
    // Strict never offers 1.2, whatever the record layer can carry.
    assert_eq!(
        names(&Policy::strict(RecordLayer::UserSpace)),
        [rustls::ProtocolVersion::TLSv1_3]
    );

    // The clock is the fixed date both configurations used.
    let now = tls_policy::clock().current_time().unwrap();
    assert_eq!(now.as_secs(), FIXED_TIME_2026_05_30);

    // ALPN is set by the policy function; secret extraction is not.
    let config = tls_policy::client_config(&KERNEL, PHASE4_TEST_ROOTS).unwrap();
    assert_eq!(config.alpn_protocols, [b"http/1.1".to_vec()]);
    assert!(!config.enable_secret_extraction);

    // The kernel record layer gets one suite; user space gets the provider's.
    let suites = |policy: &Policy| tls_policy::provider(policy).unwrap().cipher_suites.len();
    assert_eq!(suites(&KERNEL), 1);
    assert_eq!(
        suites(&USER),
        rustls_rustcrypto::provider().cipher_suites.len()
    );
}

/// Until the hybrid group exists (rung 1.2) the strict profile has nothing
/// it accepts, and it says so. It does not fall back to a classical group.
#[test]
fn strict_refuses_to_build_without_a_hybrid_group() {
    for record_layer in [RecordLayer::Kernel, RecordLayer::UserSpace] {
        let policy = Policy::strict(record_layer);
        assert_eq!(policy.profile(), Profile::Strict);
        assert_eq!(policy.record_layer(), record_layer);
        assert_eq!(
            tls_policy::provider(&policy).err(),
            Some(PolicyError::StrictUnavailable)
        );
        assert_eq!(
            tls_policy::client_config(&policy, PHASE4_TEST_ROOTS).err(),
            Some(PolicyError::StrictUnavailable)
        );
    }
}

#[test]
fn a_bad_root_is_refused() {
    assert_eq!(
        tls_policy::client_config(&KERNEL, &[b"not a certificate"]).err(),
        Some(PolicyError::BadRoot)
    );
}

fn repo(path: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Source guard: the two files that hold a TLS configuration make no choice
/// of their own. Groups, suites, versions, the verifier, the root store and
/// the clock are named only in `tls_policy`.
#[test]
fn the_two_configurations_name_no_choice_of_their_own() {
    const CHOICES: &[&str] = &[
        "kx_groups",
        "cipher_suites",
        "rustls::version::",
        "with_protocol_versions(&[",
        "rustls_rustcrypto::",
        "CryptoProvider",
        "RootCertStore",
        "with_root_certificates",
        "with_webpki_verifier",
        "dangerous()",
        "ServerCertVerifier",
        "TimeProvider",
        "UnixTime",
        "builder_with_details(Arc::new",
        "ClientConfig::builder",
    ];
    for path in [
        "userland/libneo/src/tls.rs",
        "userland/fetch-broker/src/tls.rs",
    ] {
        let source = repo(path);
        for choice in CHOICES {
            assert!(
                !source.contains(choice),
                "{path} names a TLS choice itself: `{choice}`. It belongs in tls_policy."
            );
        }
        assert!(source.contains("tls_policy::client_config("), "{path}");
    }
    // The server half of `libneo::tls` builds from the policy too.
    let libneo = repo("userland/libneo/src/tls.rs");
    assert!(libneo.contains("tls_policy::provider(&POLICY)"));
    assert!(libneo.contains("tls_policy::clock()"));
    assert!(libneo.contains("tls_policy::versions(&POLICY)"));

    // A policy cannot be changed after it is made: no setter, private fields.
    let policy = repo("userland/libneo/src/tls_policy.rs");
    assert!(!policy.contains("&mut self"));
    assert!(!policy.contains("pub profile") && !policy.contains("pub record_layer"));
}
