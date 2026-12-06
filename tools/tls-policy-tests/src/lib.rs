// SPDX-License-Identifier: MPL-2.0
//! Host tests for `libneo::tls_policy` (OT-129 rung 1).
//!
//! The module is compiled here from libneo's own source file, so these tests
//! run the code the images link.

#[path = "../../../userland/libneo/src/tls_policy.rs"]
pub mod tls_policy;

pub mod before;
pub mod fixed;
pub mod hello;

#[cfg(test)]
mod tests;

/// `libneo::tls`'s fixture, read from the same files.
pub const PHASE4_TEST_HOST: &str = "phase4.test";
pub const PHASE4_TEST_ROOTS: &[&[u8]] = &[include_bytes!(
    "../../../userland/libneo/fixtures/phase4.test.root.der"
)];
