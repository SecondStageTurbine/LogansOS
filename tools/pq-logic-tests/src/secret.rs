// SPDX-License-Identifier: MPL-2.0
//! `pq_core::Secret`'s constructors (OT-129 rung 2b.0), and the rule that
//! library code never builds a secret from an array passed by value.

use pq_core::Secret;

use crate::common::repo_root;

#[test]
fn fill_with_hands_out_the_secrets_own_storage() {
    let secret = Secret::<32>::fill_with(|bytes| {
        assert_eq!(*bytes, [0u8; 32], "it starts zeroed");
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = i as u8 + 1;
        }
        Ok::<(), ()>(())
    })
    .unwrap();
    assert_eq!(secret.as_bytes()[0], 1);
    assert_eq!(secret.as_bytes()[31], 32);
}

#[test]
fn fill_with_returns_the_fill_error_and_no_secret() {
    #[derive(Debug, PartialEq)]
    struct Failed(u8);
    let result = Secret::<64>::fill_with(|bytes| {
        // Half written, then the source fails.
        bytes[..32].fill(0xaa);
        Err(Failed(7))
    });
    assert_eq!(result.err(), Some(Failed(7)));
}

#[test]
fn copy_from_copies_and_leaves_the_callers_buffer_alone() {
    let source = [0x5au8; 32];
    let secret = Secret::copy_from(&source);
    assert_eq!(secret.as_bytes(), &source);
    assert_eq!(source, [0x5a; 32]);
}

/// `Secret::from_bytes` moves an array in and leaves the place it came from
/// unwiped. It is for known-answer tests. No library or tool source uses it.
#[test]
fn no_library_or_tool_builds_a_secret_from_an_array_by_value() {
    let root = repo_root();
    let mut checked = 0;
    for dir in [
        "userland/pq-core/src",
        "userland/signed-manifest-core/src",
        "tools/neo-sign/src",
    ] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            let uses = source.matches("Secret::from_bytes(").count();
            assert_eq!(uses, 0, "{} uses Secret::from_bytes", path.display());
            checked += 1;
        }
    }
    assert!(checked >= 12, "only {checked} source files were read");
    // The guard sees a planted use.
    let planted = "let s = Secret::from_bytes(seed);";
    assert_eq!(planted.matches("Secret::from_bytes(").count(), 1);
    // And the constructor itself is still there for the tests that need it.
    let secret = std::fs::read_to_string(root.join("userland/pq-core/src/secret.rs")).unwrap();
    assert!(secret.contains("pub fn from_bytes(bytes: [u8; N]) -> Self"));
}
