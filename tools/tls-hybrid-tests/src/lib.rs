// SPDX-License-Identifier: MPL-2.0
//! Host tests for `libneo::tls_hybrid` and the hybrid side of
//! `libneo::tls_policy` (OT-129 rung 1.2).
//!
//! Both modules are compiled here from libneo's own source files, so these
//! tests run the code an image would link.

#[path = "../../../userland/libneo/src/tls_hybrid.rs"]
pub mod tls_hybrid;
#[path = "../../../userland/libneo/src/tls_policy.rs"]
pub mod tls_policy;

/// The ClientHello reader rung 1.1's tests use, from the same file.
#[path = "../../tls-policy-tests/src/hello.rs"]
pub mod hello;
pub mod rfc7748;
pub mod script;

#[cfg(test)]
mod group_tests;
#[cfg(test)]
mod policy_tests;

/// `libneo::tls`'s fixtures, read from the same files.
pub const PHASE4_TEST_HOST: &str = "phase4.test";
pub const PHASE4_TEST_ROOTS: &[&[u8]] = &[include_bytes!(
    "../../../userland/libneo/fixtures/phase4.test.root.der"
)];
pub const PHASE4_TEST_CERT: &[u8] =
    include_bytes!("../../../userland/libneo/fixtures/phase4.test.cert.der");
pub const PHASE4_TEST_KEY: &[u8] =
    include_bytes!("../../../userland/libneo/fixtures/phase4.test.key.pkcs8.der");
