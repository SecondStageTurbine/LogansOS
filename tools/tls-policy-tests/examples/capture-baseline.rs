// SPDX-License-Identifier: MPL-2.0
//! Print the baseline ClientHellos as hex, from the frozen pre-`tls_policy`
//! configurations under the fixed random source:
//!
//! ```text
//! cargo run -p tls-policy-tests --example capture-baseline -- kernel > fixtures/hello-kernel.hex
//! cargo run -p tls-policy-tests --example capture-baseline -- user   > fixtures/hello-user.hex
//! ```
//!
//! The committed files were made this way at the commit that introduced
//! `tls_policy`. Regenerating them is a reviewed change: it means what a
//! configuration puts on the wire has changed.

use tls_policy_tests::{PHASE4_TEST_HOST, PHASE4_TEST_ROOTS, before, fixed, hello};

fn main() {
    let which = std::env::args().nth(1).unwrap_or_default();
    let _capture = fixed::Capture::begin();
    let config = match which.as_str() {
        "kernel" => before::libneo_config(fixed::provider(), PHASE4_TEST_ROOTS),
        #[cfg(feature = "tls12")]
        "user" => before::broker_config(fixed::provider(), PHASE4_TEST_ROOTS),
        other => panic!("expected `kernel` or `user`, got `{other}`"),
    };
    println!(
        "{}",
        hello::to_hex(&hello::first_flight(config, PHASE4_TEST_HOST))
    );
}
