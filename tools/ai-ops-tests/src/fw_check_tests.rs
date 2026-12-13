// SPDX-License-Identifier: MPL-2.0
//! OT-131 (the dongle note §1.3): host tests for the MT7601U firmware module
//! check, its two pins and the synthetic test blob.

use super::fw_check_logic::{
    FwCheck, FwPin, LICENCE_PIN, PRODUCT_PIN, TEST_PIN, check, test_blob_byte,
};
use sha2::{Digest, Sha256};

fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn hex(bytes: &[u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn test_blob() -> Vec<u8> {
    (0..TEST_PIN.len).map(test_blob_byte).collect()
}

/// The test blob's pin was computed independently (Python `hashlib` over the
/// same formula); `sha2` over the Rust generator must agree, and the first
/// bytes are hand-checked.
#[test]
fn test_pin_matches_the_generator() {
    let blob = test_blob();
    assert_eq!(blob.len(), 45_412);
    assert_eq!(
        &blob[..8],
        &[0x00, 0xbb, 0x77, 0x33, 0xef, 0xab, 0x66, 0x22]
    );
    assert_eq!(
        hex(&sha256(&blob)),
        "1715773314e907eb42c103029ab23b9c044d43f9ab3d4f3fd668c9b694cf944e"
    );
    assert_eq!(sha256(&blob), TEST_PIN.sha256);
}

/// The product pins in the kernel equal the pins the fetch script enforces,
/// read from the script itself, so the two can't drift apart.
#[test]
fn product_pins_match_the_fetch_script() {
    let script = include_str!("../../../scripts/fetch-mt7601u-firmware.sh");
    let value = |key: &str| -> String {
        script
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{key}=")))
            .unwrap_or_else(|| panic!("{key} missing from the fetch script"))
            .to_string()
    };
    assert_eq!(value("BLOB_LEN"), PRODUCT_PIN.len.to_string());
    assert_eq!(value("BLOB_SHA256"), hex(&PRODUCT_PIN.sha256));
    assert_eq!(value("LICENCE_LEN"), LICENCE_PIN.len.to_string());
    assert_eq!(value("LICENCE_SHA256"), hex(&LICENCE_PIN.sha256));
    assert_eq!(value("COMMIT"), "7d1d3d659ed51dc821c846aefa2fff66e988dca2");
    assert_eq!(
        TEST_PIN.len, PRODUCT_PIN.len,
        "the test blob has the vendor blob's length"
    );
    assert_ne!(TEST_PIN.sha256, PRODUCT_PIN.sha256);
}

/// Each variant the QEMU cell stages, through the one check.
#[test]
fn the_variants() {
    let blob = test_blob();
    let ok = check(Some(&blob), &TEST_PIN, sha256);
    assert_eq!(ok, FwCheck::Ok);
    assert!(ok.driver_enabled());

    assert_eq!(check(None, &TEST_PIN, sha256), FwCheck::Absent);
    assert_eq!(
        check(Some(&blob[..blob.len() - 1]), &TEST_PIN, sha256),
        FwCheck::Short
    );
    assert_eq!(check(Some(&[]), &TEST_PIN, sha256), FwCheck::Short);
    let mut long = blob.clone();
    long.push(0);
    assert_eq!(check(Some(&long), &TEST_PIN, sha256), FwCheck::Long);
    for at in [0, blob.len() / 2, blob.len() - 1] {
        let mut bad = blob.clone();
        bad[at] ^= 0x01;
        assert_eq!(
            check(Some(&bad), &TEST_PIN, sha256),
            FwCheck::HashMismatch,
            "flip at {at}"
        );
    }
    // The test blob must never pass as the vendor blob.
    assert_eq!(
        check(Some(&blob), &PRODUCT_PIN, sha256),
        FwCheck::HashMismatch
    );
    for result in [
        FwCheck::Absent,
        FwCheck::Short,
        FwCheck::Long,
        FwCheck::HashMismatch,
    ] {
        assert!(!result.driver_enabled(), "{result:?}");
    }
}

/// The digest runs only on an exact-length module.
#[test]
fn digest_only_on_exact_length() {
    let pin = FwPin {
        len: 4,
        sha256: [0; 32],
    };
    for bytes in [&[1u8, 2, 3][..], &[1, 2, 3, 4, 5][..]] {
        let result = check(Some(bytes), &pin, |_| {
            panic!("hashed a wrong-length module")
        });
        assert_ne!(result, FwCheck::Ok);
    }
}

/// The boot line's words, as the QEMU cell and the bare-metal codebook read them.
#[test]
fn words() {
    let words: Vec<&str> = [
        FwCheck::Absent,
        FwCheck::Short,
        FwCheck::Long,
        FwCheck::HashMismatch,
        FwCheck::Ok,
    ]
    .iter()
    .map(|r| r.word())
    .collect();
    assert_eq!(words, ["absent", "short", "long", "hash-mismatch", "ok"]);
}
