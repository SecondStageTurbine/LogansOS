// SPDX-License-Identifier: MPL-2.0
//! Host tests for `libneo::tls_policy` (OT-129 rung 1).
//!
//! The module is compiled here from libneo's own source file, so these tests
//! run the code the images link.

#[cfg(test)]
#[path = "../../../userland/libneo/src/tls_policy.rs"]
mod tls_policy;

#[cfg(test)]
mod hello;
#[cfg(test)]
mod tests;
