// SPDX-License-Identifier: MPL-2.0
use std::sync::Arc;

use rustls::ClientConfig;

use crate::hello::{self, Hello};
use crate::tls_policy::{self, Policy, PolicyError, Profile, RecordLayer};
use crate::{PHASE4_TEST_HOST, PHASE4_TEST_ROOTS, before, fixed};

const KERNEL: Policy = Policy::browsing(RecordLayer::Kernel);
const USER: Policy = Policy::browsing(RecordLayer::UserSpace);

/// The baseline bytes: what each configuration sent before `tls_policy`
/// existed, under the fixed random source. Made by
/// `examples/capture-baseline.rs` from the frozen old code.
const KERNEL_BASELINE: &str = include_str!("../fixtures/hello-kernel.hex");
#[cfg(feature = "tls12")]
const USER_BASELINE: &str = include_str!("../fixtures/hello-user.hex");

/// The first flight of `make()`'s configuration under the fixed random
/// source, from a rewound stream.
fn capture(make: impl FnOnce() -> ClientConfig) -> Vec<u8> {
    let _capture = fixed::Capture::begin();
    hello::first_flight(make(), PHASE4_TEST_HOST)
}

/// A client configuration from `tls_policy`, over the fixed-random provider.
fn from_policy(policy: &Policy) -> ClientConfig {
    let provider = tls_policy::shape(policy, fixed::provider()).unwrap();
    tls_policy::client_config_from(Arc::new(provider), policy, PHASE4_TEST_ROOTS).unwrap()
}

/// The kill-switch for rung 1.1, byte for byte: with the random source
/// fixed, each configuration built by `tls_policy` sends exactly the bytes
/// the old code sent. Nothing is masked: random, session id, key share and
/// extension order are all compared.
#[test]
fn both_configurations_send_the_bytes_they_sent_before() {
    // The old code repeats itself, so a difference below is a real one.
    let old_kernel = capture(|| before::libneo_config(fixed::provider(), PHASE4_TEST_ROOTS));
    assert_eq!(
        old_kernel,
        capture(|| before::libneo_config(fixed::provider(), PHASE4_TEST_ROOTS))
    );
    // The old code is the committed baseline, so the new code cannot have
    // written both sides of the comparison.
    assert_eq!(old_kernel, hello::from_hex(KERNEL_BASELINE));
    // The new code sends the baseline.
    assert_eq!(
        hello::to_hex(&capture(|| from_policy(&KERNEL))),
        KERNEL_BASELINE.trim_end()
    );

    #[cfg(feature = "tls12")]
    {
        let old_user = capture(|| before::broker_config(fixed::provider(), PHASE4_TEST_ROOTS));
        assert_eq!(
            old_user,
            capture(|| before::broker_config(fixed::provider(), PHASE4_TEST_ROOTS))
        );
        assert_eq!(old_user, hello::from_hex(USER_BASELINE));
        assert_eq!(
            hello::to_hex(&capture(|| from_policy(&USER))),
            USER_BASELINE.trim_end()
        );
    }
}

/// The byte comparison has teeth, as committed tests: a configuration that
/// differs from the baseline in one chosen thing does not send the baseline.
/// Each case changes exactly one of the things `tls_policy` decides.
#[test]
fn a_changed_choice_does_not_send_the_baseline() {
    let baseline = hello::from_hex(KERNEL_BASELINE);
    let shaped = || tls_policy::shape(&KERNEL, fixed::provider()).unwrap();
    let config = |provider| {
        tls_policy::client_config_from(Arc::new(provider), &KERNEL, PHASE4_TEST_ROOTS).unwrap()
    };

    // Unchanged, it is the baseline (so the cases below fail for their
    // change and not for the way this test builds a configuration).
    assert_eq!(capture(|| config(shaped())), baseline);

    // A different ALPN value.
    let alpn = capture(|| {
        let mut changed = config(shaped());
        changed.alpn_protocols = vec![b"h2".to_vec()];
        changed
    });
    assert_ne!(alpn, baseline, "a changed ALPN value went unnoticed");

    // The key-exchange groups in another order.
    let groups = capture(|| {
        let mut provider = shaped();
        provider.kx_groups.reverse();
        config(provider)
    });
    assert_ne!(groups, baseline, "a changed group order went unnoticed");

    // One group fewer.
    let fewer = capture(|| {
        let mut provider = shaped();
        provider.kx_groups.pop();
        config(provider)
    });
    assert_ne!(fewer, baseline, "a dropped group went unnoticed");

    // Another suite offered to the kernel record layer.
    let suites = capture(|| {
        let mut provider = shaped();
        provider.cipher_suites = fixed::provider().cipher_suites;
        config(provider)
    });
    assert_ne!(suites, baseline, "an added suite went unnoticed");

    // Another server name (not a policy choice; it shows the capture reads
    // the whole flight).
    let name = {
        let _capture = fixed::Capture::begin();
        hello::first_flight(config(shaped()), "other.test")
    };
    assert_ne!(name, baseline);

    #[cfg(feature = "tls12")]
    {
        // User space offered TLS 1.3 alone.
        let user_baseline = hello::from_hex(USER_BASELINE);
        let versions = capture(|| {
            let provider = tls_policy::shape(&USER, fixed::provider()).unwrap();
            // The kernel policy's version list (1.3 only) over user space's provider.
            tls_policy::client_config_from(Arc::new(provider), &KERNEL, PHASE4_TEST_ROOTS).unwrap()
        });
        assert_ne!(versions, user_baseline, "a dropped version went unnoticed");
    }
}

/// The fixed provider differs from the real one only in its random bytes:
/// with the real provider the hellos say the same thing, field by field.
/// (They cannot be the same bytes: the real random source is random.)
#[test]
fn the_real_provider_says_what_the_fixed_one_says() {
    let real = hello::of(
        tls_policy::client_config(&KERNEL, PHASE4_TEST_ROOTS).unwrap(),
        PHASE4_TEST_HOST,
    );
    let fixed = hello::parse(&hello::from_hex(KERNEL_BASELINE));
    assert_eq!(real, fixed);

    #[cfg(feature = "tls12")]
    {
        let real = hello::of(
            tls_policy::client_config(&USER, PHASE4_TEST_ROOTS).unwrap(),
            PHASE4_TEST_HOST,
        );
        assert_eq!(real, hello::parse(&hello::from_hex(USER_BASELINE)));
    }
}

fn extension(hello: &Hello, kind: u16) -> Vec<u8> {
    hello
        .extensions
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, body)| body.clone())
        .unwrap_or_else(|| panic!("extension {kind} is absent"))
}

/// What is sent with the hybrid feature off, in the Browsing profile (the
/// first row of the plan's table, section 13.3), against literal values.
#[test]
fn what_browsing_sends_today() {
    let kernel = hello::parse(&hello::from_hex(KERNEL_BASELINE));
    assert_eq!(
        kernel.cipher_suites,
        [0x1303],
        "TLS_CHACHA20_POLY1305_SHA256"
    );
    // supported_groups (10): X25519, P-256, P-384, in that order.
    assert_eq!(
        extension(&kernel, 10),
        [0, 6, 0x00, 0x1d, 0x00, 0x17, 0x00, 0x18]
    );
    // One key share: X25519, 32 bytes.
    assert_eq!(kernel.key_shares, [(0x001d, 32)]);
    // supported_versions (43): TLS 1.3 alone.
    assert_eq!(extension(&kernel, 43), [2, 0x03, 0x04]);

    #[cfg(feature = "tls12")]
    {
        let user = hello::parse(&hello::from_hex(USER_BASELINE));
        assert!(user.cipher_suites.len() > 1);
        assert!(user.cipher_suites.contains(&0x1303));
        assert_eq!(extension(&user, 10), extension(&kernel, 10));
        assert_eq!(user.key_shares, [(0x001d, 32)]);
        // TLS 1.3, then TLS 1.2.
        assert_eq!(extension(&user, 43), [4, 0x03, 0x04, 0x03, 0x03]);
        assert_ne!(user, kernel);
    }
}

#[test]
fn the_parts_a_configuration_does_not_put_on_the_wire() {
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
    assert_eq!(now.as_secs(), before::FIXED_TIME_2026_05_30);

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
/// it accepts, and it says so before any connection object exists. It does
/// not fall back to a classical group.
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

/// A record layer and a provider with no suite in common is an error, not an
/// empty offer.
#[test]
fn an_empty_offer_is_refused() {
    // A provider without ChaCha20-Poly1305 has nothing the kernel can carry.
    let mut no_chacha = rustls_rustcrypto::provider();
    no_chacha
        .cipher_suites
        .retain(|s| s.suite() != rustls::CipherSuite::TLS13_CHACHA20_POLY1305_SHA256);
    assert_eq!(
        tls_policy::shape(&KERNEL, no_chacha).err(),
        Some(PolicyError::Refused)
    );
    let mut no_groups = rustls_rustcrypto::provider();
    no_groups.kx_groups.clear();
    assert_eq!(
        tls_policy::shape(&USER, no_groups).err(),
        Some(PolicyError::Refused)
    );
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

/// What a TLS consumer may not write itself. Each entry is the text the
/// guard looks for and a line that, planted in a consumer, the guard must
/// catch (the seeded negative control).
const FORBIDDEN: &[(&str, &str)] = &[
    // A provider built or changed in place.
    (
        "rustls_rustcrypto::",
        "let p = rustls_rustcrypto::provider();",
    ),
    ("CryptoProvider", "fn f(p: CryptoProvider) {}"),
    // A group or suite assignment.
    ("kx_groups", "provider.kx_groups.truncate(1);"),
    ("cipher_suites", "provider.cipher_suites = vec![suite];"),
    // A version list.
    ("rustls::version::", "let v = &rustls::version::TLS12;"),
    ("with_protocol_versions(&[", ".with_protocol_versions(&[v])"),
    // A verifier or a root store.
    ("RootCertStore", "let s = RootCertStore::empty();"),
    ("with_root_certificates", ".with_root_certificates(store)"),
    ("with_webpki_verifier", ".with_webpki_verifier(verifier)"),
    (
        "dangerous()",
        "config.dangerous().set_certificate_verifier(v);",
    ),
    ("ServerCertVerifier", "impl ServerCertVerifier for V {}"),
    // A clock.
    ("TimeProvider", "impl TimeProvider for T {}"),
    ("UnixTime", "let t = UnixTime::now();"),
    // The hybrid groups, taken or built outside the policy (rung 1.2).
    ("tls_hybrid", "use crate::tls_hybrid::HybridGroup;"),
    (
        "shape_with",
        "let p = tls_policy::shape_with(&policy, base, &groups);",
    ),
    // A configuration built without the policy function.
    (
        "ClientConfig::builder",
        "let c = ClientConfig::builder_with_details(p, t);",
    ),
];

fn choices_named(source: &str) -> Vec<&'static str> {
    FORBIDDEN
        .iter()
        .map(|(text, _)| *text)
        .filter(|text| source.contains(text))
        .collect()
}

/// Source guard: the two files that hold a TLS configuration make no choice
/// of their own. Groups, suites, versions, the verifier, the root store and
/// the clock are named only in `tls_policy`.
#[test]
fn the_two_configurations_name_no_choice_of_their_own() {
    for path in [
        "userland/libneo/src/tls.rs",
        "userland/fetch-broker/src/tls.rs",
    ] {
        let source = repo(path);
        assert_eq!(
            choices_named(&source),
            Vec::<&str>::new(),
            "{path} names a TLS choice itself. It belongs in tls_policy."
        );
        assert!(source.contains("tls_policy::client_config("), "{path}");

        // Seeded negative controls: each forbidden thing, planted in this
        // very file, is caught, and caught as itself.
        for (text, planted) in FORBIDDEN {
            let seeded = format!("{source}\n{planted}\n");
            assert!(
                choices_named(&seeded).contains(text),
                "the guard missed `{planted}` planted in {path}"
            );
        }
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
    // The provider-taking functions are not exported from libneo.
    assert!(policy.contains("pub(crate) fn shape("));
    assert!(policy.contains("pub(crate) fn client_config_from("));
}
