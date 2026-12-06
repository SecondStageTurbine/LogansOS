// SPDX-License-Identifier: MPL-2.0
//! The two TLS client configurations as they were before `tls_policy`
//! existed: frozen copies of `libneo::tls::client_config` and the fetch
//! broker's `config` at 922612e97, the commit before rung 1.1.
//!
//! They are the kill-switch reference. The one change from the originals is
//! that each takes its base provider as an argument, where the original
//! called `rustls_rustcrypto::provider()`, so a test can fix the random
//! source. Do not "tidy" them to call `tls_policy`.

use std::sync::Arc;
use std::time::Duration;

use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, UnixTime};
use rustls::time_provider::TimeProvider;
use rustls::{ClientConfig, RootCertStore};

pub const FIXED_TIME_2026_05_30: u64 = 1_780_185_600;

#[derive(Debug)]
struct FixedTime;

impl TimeProvider for FixedTime {
    fn current_time(&self) -> Option<UnixTime> {
        Some(UnixTime::since_unix_epoch(Duration::from_secs(
            FIXED_TIME_2026_05_30,
        )))
    }
}

fn root_store(roots: &[&[u8]]) -> RootCertStore {
    let mut store = RootCertStore::empty();
    for root in roots {
        store.add(CertificateDer::from(*root)).unwrap();
    }
    store
}

/// `libneo::tls::client_config`, with its `provider()` inlined.
pub fn libneo_config(base: CryptoProvider, roots: &[&[u8]]) -> ClientConfig {
    let mut provider = base;
    provider.cipher_suites = vec![rustls_rustcrypto::TLS13_CHACHA20_POLY1305_SHA256];
    let mut config = ClientConfig::builder_with_details(Arc::new(provider), Arc::new(FixedTime))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_root_certificates(root_store(roots))
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    config.enable_secret_extraction = true;
    config
}

/// The fetch broker's `config`.
#[cfg(feature = "tls12")]
pub fn broker_config(base: CryptoProvider, roots: &[&[u8]]) -> ClientConfig {
    let provider = Arc::new(base);
    let mut config = ClientConfig::builder_with_details(provider, Arc::new(FixedTime))
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .unwrap()
        .with_root_certificates(root_store(roots))
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    config
}
