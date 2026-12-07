// SPDX-License-Identifier: MPL-2.0
//! The byte oracle: the fixture objects, laid out by hand.
//!
//! Nothing here uses `signed-manifest-core` or `pq-core`. Every field is
//! written as literal bytes in the order
//! `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md` gives. The public keys
//! and signatures come from two other implementations: Ed25519 from OpenSSL
//! (`fixtures/ed25519.txt`, made by `fixtures/make-fixtures.sh`) and
//! ML-DSA-87 from the `fips204` crate.

use std::sync::LazyLock;

use fips204::ml_dsa_87;
use fips204::traits::{KeyGen as _, SerDes as _, Signer as _};
use sha2::{Digest, Sha512};

/// The fixture's private seeds. Test keys: they protect nothing.
pub const ROOT_A_ED25519_SEED: [u8; 32] = [0x11; 32];
pub const ROOT_A_MLDSA87_SEED: [u8; 32] = [0x12; 32];
pub const RELEASE_1_ED25519_SEED: [u8; 32] = [0x21; 32];
pub const RELEASE_1_MLDSA87_SEED: [u8; 32] = [0x22; 32];
pub const ROOT_B_ED25519_SEED: [u8; 32] = [0x31; 32];
pub const ROOT_B_MLDSA87_SEED: [u8; 32] = [0x32; 32];
pub const RELEASE_2_ED25519_SEED: [u8; 32] = [0x41; 32];
pub const RELEASE_2_MLDSA87_SEED: [u8; 32] = [0x42; 32];

/// The two artifacts the fixture release names, with their real contents.
pub const BOOT_ISO: &[u8] = b"boot image bytes";
pub const KERNEL: &[u8] = b"kernel";

const ED25519_FIXTURE: &str = include_str!("../fixtures/ed25519.txt");

/// One value from the OpenSSL fixture file (`name = hex`).
pub fn openssl(name: &str) -> Vec<u8> {
    let line = ED25519_FIXTURE
        .lines()
        .find_map(|l| {
            l.strip_prefix(name)
                .and_then(|rest| rest.strip_prefix(" = "))
        })
        .unwrap_or_else(|| panic!("fixtures/ed25519.txt has no entry {name}"));
    (0..line.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&line[i..i + 2], 16).expect("hex"))
        .collect()
}

/// An ML-DSA-87 public key from its seed, by `fips204`.
pub fn mldsa87_public(seed: &[u8; 32]) -> Vec<u8> {
    ml_dsa_87::KG::keygen_from_seed(seed)
        .0
        .into_bytes()
        .to_vec()
}

/// A deterministic ML-DSA-87 signature, by `fips204`.
pub fn mldsa87_sign(seed: &[u8; 32], message: &[u8], context: &[u8]) -> Vec<u8> {
    let (_, private) = ml_dsa_87::KG::keygen_from_seed(seed);
    private
        .try_sign_with_seed(&[0u8; 32], message, context)
        .expect("sign")
        .to_vec()
}

fn sha512_32(parts: &[&[u8]]) -> Vec<u8> {
    let mut hash = Sha512::new();
    for part in parts {
        hash.update(part);
    }
    hash.finalize()[..32].to_vec()
}

/// Key identifier: first 32 bytes of SHA-512(suite tag ‖ public key).
pub fn ed25519_key_id(public: &[u8]) -> Vec<u8> {
    sha512_32(&[&[0x01, 0x00, 0x01, 0x01], public])
}

pub fn mldsa87_key_id(public: &[u8]) -> Vec<u8> {
    sha512_32(&[&[0x01, 0x00, 0x02, 0x01], public])
}

/// Pair identifier: first 32 bytes of SHA-512(Ed25519 id ‖ ML-DSA-87 id).
pub fn pair_id(ed25519_public: &[u8], mldsa87_public: &[u8]) -> Vec<u8> {
    sha512_32(&[
        &ed25519_key_id(ed25519_public),
        &mldsa87_key_id(mldsa87_public),
    ])
}

/// Root metadata version 1: root pair A authorises release pair 1.
pub fn root_v1_body() -> Vec<u8> {
    [
        &[0x01, 0x00, 0x00, 0x00][..],            // root version 1
        &[0x01, 0x00, 0x00, 0x00],                // policy epoch 1
        &openssl("public.root_a"),                // root pair: Ed25519 key, 32 bytes
        &mldsa87_public(&ROOT_A_MLDSA87_SEED),    // root pair: ML-DSA-87 key, 2592 bytes
        &[0x01, 0x00, 0x00, 0x00],                // release key version 1
        &openssl("public.release_1"),             // release pair: Ed25519 key
        &mldsa87_public(&RELEASE_1_MLDSA87_SEED), // release pair: ML-DSA-87 key
        &[0x01, 0x00, 0x00, 0x00],                // lowest release key version accepted: 1
    ]
    .concat()
}

/// Root metadata version 2: root pair B, release pair 2 at key version 2,
/// release key version 1 retired, policy epoch raised to 2.
pub fn root_v2_body() -> Vec<u8> {
    [
        &[0x02, 0x00, 0x00, 0x00][..], // root version 2
        &[0x02, 0x00, 0x00, 0x00],     // policy epoch 2
        &openssl("public.root_b"),
        &mldsa87_public(&ROOT_B_MLDSA87_SEED),
        &[0x02, 0x00, 0x00, 0x00], // release key version 2
        &openssl("public.release_2"),
        &mldsa87_public(&RELEASE_2_MLDSA87_SEED),
        &[0x02, 0x00, 0x00, 0x00], // lowest release key version accepted: 2
    ]
    .concat()
}

/// The fixture release manifest, signed by release pair 1.
pub fn release_body() -> Vec<u8> {
    let pair = pair_id(
        &openssl("public.release_1"),
        &mldsa87_public(&RELEASE_1_MLDSA87_SEED),
    );
    [
        &pair[..],                             //   0: release pair identifier, 32
        &[0x01, 0x00, 0x00, 0x00],             //  32: release key version 1
        &[0x01, 0x00, 0x00, 0x00],             //  36: policy epoch 1
        &[0x01, 0x00, 0x00, 0x00],             //  40: kernel root version 1
        &[0x07, 0, 0, 0, 0, 0, 0, 0],          //  44: sequence 7
        &[0x03, 0, 0, 0, 0, 0, 0, 0],          //  52: lowest installed sequence 3
        b"logansos\0\0\0\0\0\0\0\0",           //  60: product, 16
        b"x86_64-uefi\0\0\0\0\0",              //  76: platform, 16
        &[0x00, 0x00, 0x01, 0x00, 0x02, 0x00], //  92: version 0.1.2
        &[0x59, 0x01, 0x00, 0x00],             //  98: build 345
        &[0x00, 0xd2, 0x49, 0x6b, 0, 0, 0, 0], // 102: created 1 800 000 000
        &[0x00, 0xb3, 0x3f, 0x71, 0, 0, 0, 0], // 110: expires 1 900 000 000
        &[0x01, 0x00, 0x01, 0x04],             // 118: digest suite tag, SHA-512
        &[0x02, 0x00],                         // 122: two artifacts
        &[0x01, 0x08],                         // 124: kind 1 (boot image), name length 8
        b"boot.iso",
        &[0x10, 0, 0, 0, 0, 0, 0, 0], //      length 16
        &Sha512::digest(BOOT_ISO),    //      SHA-512, 64
        &[0x02, 0x06],                //      kind 2 (kernel), name length 6
        b"kernel",
        &[0x06, 0, 0, 0, 0, 0, 0, 0], //      length 6
        &Sha512::digest(KERNEL),
    ]
    .concat()
}

/// The bytes both signatures cover: the prefix, header bytes 8..16, the body.
pub fn signed_message(role: u8, body: &[u8]) -> Vec<u8> {
    let length = u32::try_from(body.len())
        .expect("body length")
        .to_le_bytes();
    [
        &b"LogansOS signed object v1\0"[..],
        &[0x01, 0x00], // envelope version 1
        &[role, 0x00], // role, reserved
        &length,       // body length
        body,
    ]
    .concat()
}

/// A whole envelope around `body`, with signatures from OpenSSL and fips204.
pub fn envelope(
    role: u8,
    body: &[u8],
    ed25519_public: &[u8],
    ed25519_signature: &[u8],
    mldsa87_seed: &[u8; 32],
) -> Vec<u8> {
    let context: &[u8] = match role {
        1 => b"LogansOS/root",
        2 => b"LogansOS/release",
        _ => panic!("role"),
    };
    let message = signed_message(role, body);
    let length = u32::try_from(body.len())
        .expect("body length")
        .to_le_bytes();
    assert_eq!(ed25519_signature.len(), 64);
    [
        &b"NEOSIG1\0"[..],         // 0: magic
        &[0x01, 0x00],             // 8: envelope version 1
        &[role, 0x00],             // 10: role, reserved
        &length,                   // 12: body length
        body,                      // 16: body
        &[0x01, 0x00, 0x01, 0x01], // suite tag, Ed25519
        &ed25519_key_id(ed25519_public),
        ed25519_signature,
        &[0x01, 0x00, 0x02, 0x01], // suite tag, ML-DSA-87
        &mldsa87_key_id(&mldsa87_public(mldsa87_seed)),
        &mldsa87_sign(mldsa87_seed, &message, context),
    ]
    .concat()
}

/// The fixture objects, complete. Each is built once: making one signs with
/// an unoptimised ML-DSA-87.
pub fn root_v1_object() -> Vec<u8> {
    static OBJECT: LazyLock<Vec<u8>> = LazyLock::new(build_root_v1_object);
    OBJECT.clone()
}

fn build_root_v1_object() -> Vec<u8> {
    envelope(
        1,
        &root_v1_body(),
        &openssl("public.root_a"),
        &openssl("signature.root_v1.by_root_a"),
        &ROOT_A_MLDSA87_SEED,
    )
}

pub fn release_object() -> Vec<u8> {
    static OBJECT: LazyLock<Vec<u8>> = LazyLock::new(build_release_object);
    OBJECT.clone()
}

fn build_release_object() -> Vec<u8> {
    envelope(
        2,
        &release_body(),
        &openssl("public.release_1"),
        &openssl("signature.release.by_release_1"),
        &RELEASE_1_MLDSA87_SEED,
    )
}

/// The rotation to root version 2: signed by the new root B, then by A.
pub fn root_v2_rotation() -> Vec<u8> {
    static OBJECT: LazyLock<Vec<u8>> = LazyLock::new(build_root_v2_rotation);
    OBJECT.clone()
}

fn build_root_v2_rotation() -> Vec<u8> {
    let body = root_v2_body();
    let by_new = envelope(
        1,
        &body,
        &openssl("public.root_b"),
        &openssl("signature.root_v2.by_root_b"),
        &ROOT_B_MLDSA87_SEED,
    );
    let by_old = envelope(
        1,
        &body,
        &openssl("public.root_a"),
        &openssl("signature.root_v2.by_root_a"),
        &ROOT_A_MLDSA87_SEED,
    );
    [by_new, by_old].concat()
}
