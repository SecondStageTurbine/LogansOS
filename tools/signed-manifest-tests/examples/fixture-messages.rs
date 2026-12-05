// SPDX-License-Identifier: MPL-2.0
//! Writes the messages `fixtures/make-fixtures.sh` signs with OpenSSL.
//! Usage: `fixture-messages OUT_DIR` (after the script has written the
//! public keys into `fixtures/ed25519.txt`).

use signed_manifest_tests::oracle;

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("OUT_DIR"));
    let write = |name: &str, bytes: Vec<u8>| std::fs::write(out.join(name), bytes).expect("write");
    write(
        "root_v1.msg",
        oracle::signed_message(1, &oracle::root_v1_body()),
    );
    write(
        "root_v2.msg",
        oracle::signed_message(1, &oracle::root_v2_body()),
    );
    write(
        "release.msg",
        oracle::signed_message(2, &oracle::release_body()),
    );
}
