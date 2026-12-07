// SPDX-License-Identifier: MPL-2.0
//! The group on its own: the byte layout against vectors laid out by hand,
//! the refusals, and each random draw failing.
//!
//! **The oracle.** ML-KEM's bytes are NIST's ACVP vectors
//! (`third_party/acvp-vectors`, hashes pinned below); X25519's are RFC 7748's
//! (`rfc7748.rs`). Each expected share and secret below is those bytes laid
//! side by side by the test, in the order the specification gives. Nothing
//! expected is computed by the code under test.

use std::path::PathBuf;

use fips203::ml_kem_768 as kem2;
use fips203::traits::{Encaps as _, SerDes as _};
use rustls::crypto::{ActiveKeyExchange, SupportedKxGroup};
use rustls::{Error, NamedGroup, PeerMisbehaved, ProtocolVersion};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::rfc7748::*;
use crate::script::{self, Draw};
use crate::tls_hybrid::{
    CLIENT_SHARE_LEN, HybridGroup, SERVER_SHARE_LEN, SHARED_SECRET_LEN, X25519Group,
};

static HYBRID: HybridGroup = HybridGroup::new(script::fill);
static X25519: X25519Group = X25519Group::new(script::fill);

const EK: usize = 1184;
const CT: usize = 1088;

// ---- fixtures ----

const FIXTURE_SHA256: [(&str, &str); 2] = [
    (
        "ML-KEM-keyGen-FIPS203",
        "e1fe27f160843b54c2411db669c333e913f8d0f8313cffe19f210d5b9ac8f3cb",
    ),
    (
        "ML-KEM-encapDecap-FIPS203",
        "b62c14fe2c1aae662ac7dc7cbc6322c95ba0b95f7ef1e27160495ceda8d2dd2f",
    ),
];

fn fixture(name: &str) -> Value {
    let want = FIXTURE_SHA256.iter().find(|(n, _)| *n == name).unwrap().1;
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../third_party/acvp-vectors")
        .join(format!("{name}.json"));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let got: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(
        got, want,
        "fixture {name} does not match its pinned SHA-256"
    );
    serde_json::from_slice(&bytes).unwrap()
}

/// The cases of the ML-KEM-768 group with this function (and, for key
/// generation, no function field). Panics if there is none.
fn cases(doc: &Value, function: Option<&str>) -> Vec<Value> {
    let group = doc["testGroups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["parameterSet"] == "ML-KEM-768" && g["function"].as_str() == function)
        .expect("an ML-KEM-768 group");
    let cases = group["tests"].as_array().unwrap().clone();
    assert!(!cases.is_empty());
    cases
}

fn field(case: &Value, name: &str) -> Vec<u8> {
    let text = case[name].as_str().unwrap();
    assert!(text.len().is_multiple_of(2));
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// A key-generation vector: the 64-byte seed (`d` then `z`) and its key.
fn keygen_vector(index: usize) -> (Vec<u8>, Vec<u8>) {
    let case = &cases(&fixture("ML-KEM-keyGen-FIPS203"), None)[index];
    let mut seed = field(case, "d");
    seed.extend(field(case, "z"));
    (seed, field(case, "ek"))
}

struct Encap {
    ek: Vec<u8>,
    m: Vec<u8>,
    c: Vec<u8>,
    k: Vec<u8>,
}

fn encap_vector(index: usize) -> Encap {
    let case = &cases(&fixture("ML-KEM-encapDecap-FIPS203"), Some("encapsulation"))[index];
    Encap {
        ek: field(case, "ek"),
        m: field(case, "m"),
        c: field(case, "c"),
        k: field(case, "k"),
    }
}

fn join(a: &[u8], b: &[u8]) -> Vec<u8> {
    [a, b].concat()
}

fn bad_share<T>(result: Result<T, Error>) {
    match result {
        Err(Error::PeerMisbehaved(PeerMisbehaved::InvalidKeyShare)) => {}
        Err(other) => panic!("expected InvalidKeyShare, got {other:?}"),
        Ok(_) => panic!("expected InvalidKeyShare, got a result"),
    }
}

fn no_random<T>(result: Result<T, Error>) {
    match result {
        Err(Error::FailedToGetRandomBytes) => {}
        Err(other) => panic!("expected FailedToGetRandomBytes, got {other:?}"),
        Ok(_) => panic!("expected FailedToGetRandomBytes, got a result"),
    }
}

/// A client exchange started from a known seed and X25519 key.
fn client(seed: &[u8], x25519_private: &[u8; 32]) -> Box<dyn ActiveKeyExchange> {
    script::set(vec![
        Draw::Bytes(seed.to_vec()),
        Draw::Bytes(x25519_private.to_vec()),
    ]);
    let kx = HYBRID.start().unwrap();
    assert_eq!(script::taken(), [64, 32], "client draws: seed, then key");
    assert_eq!(script::unexpected(), 0);
    kx
}

// ---- the layout oracle ----

#[test]
fn the_sizes_are_the_specifications() {
    assert_eq!(CLIENT_SHARE_LEN, 1216);
    assert_eq!(SERVER_SHARE_LEN, 1120);
    assert_eq!(SHARED_SECRET_LEN, 64);
    assert_eq!(u16::from(HYBRID.name()), 0x11ec);
    assert_eq!(HYBRID.name(), NamedGroup::X25519MLKEM768);
}

#[test]
fn the_client_share_is_the_encapsulation_key_then_the_x25519_key() {
    for index in [0, 7, 24] {
        let (seed, ek) = keygen_vector(index);
        // RFC 7748: the scalar 09 00.. has the public key B*B.
        let kx = client(&seed, &BASEPOINT);
        assert_eq!(kx.pub_key(), join(&ek, &BASEPOINT_TIMES_BASEPOINT));
        assert_eq!(kx.group(), NamedGroup::X25519MLKEM768);
        let (group, classical) = kx.hybrid_component().unwrap();
        assert_eq!(group, NamedGroup::X25519);
        assert_eq!(classical, BASEPOINT_TIMES_BASEPOINT);
    }
}

#[test]
fn the_server_share_is_the_ciphertext_then_the_x25519_key() {
    for index in [0, 11, 24] {
        let v = encap_vector(index);
        // The client's X25519 share is the base point, the server's key the
        // scalar 09 00..: its public key and the shared value are both B*B.
        script::set(vec![
            Draw::Bytes(v.m.clone()),
            Draw::Bytes(BASEPOINT.to_vec()),
        ]);
        let done = HYBRID.start_and_complete(&join(&v.ek, &BASEPOINT)).unwrap();
        assert_eq!(script::taken(), [32, 32], "server draws: m, then key");
        assert_eq!(done.group, NamedGroup::X25519MLKEM768);
        assert_eq!(done.pub_key, join(&v.c, &BASEPOINT_TIMES_BASEPOINT));
        assert_eq!(
            done.secret.secret_bytes(),
            join(&v.k, &BASEPOINT_TIMES_BASEPOINT)
        );
    }
}

#[test]
fn the_servers_secret_is_the_mlkem_secret_then_the_x25519_secret() {
    for (index, scalar, point, output) in [
        (3, SCALAR_1, POINT_1, OUTPUT_1),
        (19, SCALAR_2, POINT_2, OUTPUT_2),
    ] {
        let v = encap_vector(index);
        script::set(vec![Draw::Bytes(v.m.clone()), Draw::Bytes(scalar.to_vec())]);
        let done = HYBRID.start_and_complete(&join(&v.ek, &point)).unwrap();
        assert_eq!(&done.pub_key[..CT], v.c);
        let secret = done.secret.secret_bytes();
        assert_eq!(secret, join(&v.k, &output));
        // The halves the other way round are a different 64 bytes.
        assert_ne!(secret, join(&output, &v.k));
    }
}

#[test]
fn the_clients_secret_is_the_mlkem_secret_then_the_x25519_secret() {
    for (index, scalar, point, output) in [
        (1, SCALAR_1, POINT_1, OUTPUT_1),
        (20, SCALAR_2, POINT_2, OUTPUT_2),
    ] {
        let (seed, ek) = keygen_vector(index);
        // The ACVP decapsulation vectors give an expanded private key, which
        // pq-core does not accept. So the ciphertext for this seed's key is
        // made by a second implementation, from a fixed message.
        let ek2 = kem2::EncapsKey::try_from_bytes(ek.clone().try_into().unwrap()).unwrap();
        let (k2, ct2) = ek2.encaps_from_seed(&[0x5a; 32]);
        let kx = client(&seed, &scalar);
        let secret = kx.complete(&join(&ct2.into_bytes(), &point)).unwrap();
        assert_eq!(secret.secret_bytes(), join(&k2.into_bytes(), &output));
        assert_eq!(script::taken(), [64, 32], "completing draws nothing");
    }
}

#[test]
fn the_classical_share_alone_gives_the_x25519_secret() {
    let (seed, _) = keygen_vector(2);
    let kx = client(&seed, &SCALAR_1);
    let secret = kx.complete_hybrid_component(&POINT_1).unwrap();
    assert_eq!(secret.secret_bytes(), OUTPUT_1);
}

#[test]
fn the_fallible_x25519_group_matches_the_rfc() {
    script::set(vec![Draw::Bytes(BASEPOINT.to_vec())]);
    let kx = X25519.start().unwrap();
    assert_eq!(kx.pub_key(), BASEPOINT_TIMES_BASEPOINT);
    assert_eq!(kx.group(), NamedGroup::X25519);
    assert!(kx.hybrid_component().is_none());

    script::set(vec![Draw::Bytes(SCALAR_2.to_vec())]);
    let kx = X25519.start().unwrap();
    assert_eq!(kx.complete(&POINT_2).unwrap().secret_bytes(), OUTPUT_2);
}

// ---- both sides agree ----

fn stream(seed: u64) -> impl FnMut(usize) -> Vec<u8> {
    let mut state = seed;
    move |len| {
        (0..len)
            .map(|_| {
                state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
                let mut z = state;
                z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                (z ^ (z >> 31)) as u8
            })
            .collect()
    }
}

#[test]
fn client_and_server_agree_and_an_altered_ciphertext_does_not() {
    let mut bytes = stream(0x1_2026_1207);
    for round in 0..25 {
        script::set(vec![
            Draw::Bytes(bytes(64)),
            Draw::Bytes(bytes(32)),
            Draw::Bytes(bytes(32)),
            Draw::Bytes(bytes(32)),
        ]);
        let kx = HYBRID.start().unwrap();
        let done = HYBRID.start_and_complete(kx.pub_key()).unwrap();
        assert_eq!(done.pub_key.len(), SERVER_SHARE_LEN);

        assert_eq!(script::remaining(), 0);
        assert_eq!(script::unexpected(), 0);

        let secret = kx.complete(&done.pub_key).unwrap();
        assert_eq!(secret.secret_bytes().len(), SHARED_SECRET_LEN);
        assert_eq!(
            secret.secret_bytes(),
            done.secret.secret_bytes(),
            "round {round}"
        );

        script::set(vec![Draw::Bytes(bytes(64)), Draw::Bytes(bytes(32))]);
        let kx = HYBRID.start().unwrap();
        script::set(vec![Draw::Bytes(bytes(32)), Draw::Bytes(bytes(32))]);
        let done = HYBRID.start_and_complete(kx.pub_key()).unwrap();
        // An altered ciphertext is not an error: ML-KEM gives its rejection
        // secret, and the two sides then disagree (the handshake's MAC fails).
        let mut altered = done.pub_key.clone();
        altered[round * 40] ^= 0x10;
        let secret = kx.complete(&altered).unwrap();
        assert_ne!(
            secret.secret_bytes(),
            done.secret.secret_bytes(),
            "round {round}"
        );
        // Only the ML-KEM half differs.
        assert_eq!(
            secret.secret_bytes()[32..],
            done.secret.secret_bytes()[32..]
        );
    }
}

#[test]
fn a_hybrid_client_and_a_classical_server_agree_on_x25519() {
    let mut bytes = stream(7);
    script::set(vec![
        Draw::Bytes(bytes(64)),
        Draw::Bytes(bytes(32)),
        Draw::Bytes(bytes(32)),
    ]);
    let kx = HYBRID.start().unwrap();
    let (_, classical) = kx.hybrid_component().unwrap();
    let done = X25519.start_and_complete(classical).unwrap();
    let secret = kx.complete_hybrid_component(&done.pub_key).unwrap();
    assert_eq!(secret.secret_bytes(), done.secret.secret_bytes());
    assert_eq!(secret.secret_bytes().len(), 32);
}

// ---- refusals ----

#[test]
fn a_share_of_any_other_length_is_refused() {
    let v = encap_vector(0);
    let share = join(&v.ek, &POINT_1);
    for len in [0, 32, EK, CLIENT_SHARE_LEN - 1, CLIENT_SHARE_LEN + 1] {
        let mut wrong = share.clone();
        wrong.resize(len, 0);
        script::set(vec![]);
        bad_share(HYBRID.start_and_complete(&wrong));
        assert!(script::taken().is_empty(), "refused before any draw");
    }

    let (seed, _) = keygen_vector(0);
    let server = join(&v.c, &POINT_1);
    for len in [0, 32, CT, SERVER_SHARE_LEN - 1, SERVER_SHARE_LEN + 1] {
        let mut wrong = server.clone();
        wrong.resize(len, 0);
        bad_share(client(&seed, &SCALAR_1).complete(&wrong));
    }
    for len in [0, 31, 33, SERVER_SHARE_LEN] {
        bad_share(client(&seed, &SCALAR_1).complete_hybrid_component(&vec![9; len]));
    }
    script::set(vec![Draw::Bytes(SCALAR_1.to_vec())]);
    bad_share(X25519.start().unwrap().complete(&[9; 31]));
}

#[test]
fn an_encapsulation_key_that_fails_its_check_is_refused() {
    let doc = fixture("ML-KEM-encapDecap-FIPS203");
    let invalid: Vec<Value> = cases(&doc, Some("encapsulationKeyCheck"))
        .into_iter()
        .filter(|case| !case["testPassed"].as_bool().unwrap())
        .collect();
    assert!(!invalid.is_empty(), "the fixture has invalid keys");
    let mut refused = 0;
    for case in &invalid {
        let ek = field(case, "ek");
        if ek.len() != EK {
            continue;
        }
        script::set(vec![]);
        bad_share(HYBRID.start_and_complete(&join(&ek, &POINT_1)));
        assert!(script::taken().is_empty(), "refused before any draw");
        refused += 1;
    }
    assert!(refused > 0, "no invalid key of the right length was tried");
}

/// Two shares that make X25519's result all zero for every private key:
/// u = 0 and u = 1 (points of low order).
fn zero_result_shares() -> [[u8; 32]; 2] {
    let mut one = [0u8; 32];
    one[0] = 1;
    [[0u8; 32], one]
}

#[test]
fn an_all_zero_x25519_result_is_refused_on_every_path() {
    let v = encap_vector(5);
    let (seed, ek) = keygen_vector(5);
    let ek2 = kem2::EncapsKey::try_from_bytes(ek.clone().try_into().unwrap()).unwrap();
    let (_, ct2) = ek2.encaps_from_seed(&[0x33; 32]);
    let ct2 = ct2.into_bytes();
    for low in zero_result_shares() {
        // The server, given a valid encapsulation key and a bad X25519 share.
        script::set(vec![
            Draw::Bytes(v.m.clone()),
            Draw::Bytes(SCALAR_1.to_vec()),
        ]);
        bad_share(HYBRID.start_and_complete(&join(&v.ek, &low)));

        // The client, given a valid ciphertext and a bad X25519 share.
        bad_share(client(&seed, &SCALAR_1).complete(&join(&ct2, &low)));

        // The classical share alone.
        bad_share(client(&seed, &SCALAR_1).complete_hybrid_component(&low));

        // The fallible X25519 group, both sides.
        script::set(vec![Draw::Bytes(SCALAR_2.to_vec())]);
        bad_share(X25519.start().unwrap().complete(&low));
        script::set(vec![Draw::Bytes(SCALAR_2.to_vec())]);
        bad_share(X25519.start_and_complete(&low));
    }
    // The same calls with a good share succeed, so the refusals above are
    // the zero check and nothing else.
    script::set(vec![
        Draw::Bytes(v.m.clone()),
        Draw::Bytes(SCALAR_1.to_vec()),
    ]);
    HYBRID.start_and_complete(&join(&v.ek, &POINT_1)).unwrap();
    client(&seed, &SCALAR_1)
        .complete(&join(&ct2, &POINT_1))
        .unwrap();
}

// ---- every random draw can fail ----

#[test]
fn a_failed_draw_for_the_clients_mlkem_seed_is_an_error() {
    script::set(vec![Draw::Fail, Draw::Bytes(SCALAR_1.to_vec())]);
    no_random(HYBRID.start());
    assert_eq!(script::taken(), [64], "nothing is drawn after the failure");
    assert_eq!(script::unexpected(), 0);
}

#[test]
fn a_failed_draw_for_the_clients_x25519_key_is_an_error() {
    let (seed, _) = keygen_vector(0);
    script::set(vec![Draw::Bytes(seed), Draw::Fail]);
    no_random(HYBRID.start());
    assert_eq!(script::taken(), [64, 32]);
    assert_eq!(script::unexpected(), 0);
}

#[test]
fn a_failed_draw_for_the_servers_encapsulation_is_an_error() {
    let v = encap_vector(0);
    script::set(vec![Draw::Fail, Draw::Bytes(SCALAR_1.to_vec())]);
    no_random(HYBRID.start_and_complete(&join(&v.ek, &POINT_1)));
    assert_eq!(script::taken(), [32], "nothing is drawn after the failure");
    assert_eq!(script::unexpected(), 0);
}

#[test]
fn a_failed_draw_for_the_servers_x25519_key_is_an_error() {
    let v = encap_vector(0);
    script::set(vec![Draw::Bytes(v.m.clone()), Draw::Fail]);
    no_random(HYBRID.start_and_complete(&join(&v.ek, &POINT_1)));
    assert_eq!(script::taken(), [32, 32]);
    assert_eq!(script::unexpected(), 0);
}

#[test]
fn a_failed_draw_for_the_classical_group_is_an_error() {
    script::set(vec![Draw::Fail]);
    no_random(X25519.start());
    script::set(vec![Draw::Fail]);
    no_random(X25519.start_and_complete(&POINT_1));
    assert_eq!(script::taken(), [32]);
}

#[test]
fn a_draw_after_a_failure_does_not_reuse_an_earlier_key() {
    let (seed, _) = keygen_vector(0);
    script::set(vec![
        Draw::Bytes(seed.clone()),
        Draw::Bytes(SCALAR_1.to_vec()),
        Draw::Fail,
    ]);
    let first = HYBRID.start().unwrap();
    assert_eq!(first.pub_key().len(), CLIENT_SHARE_LEN);
    // The source is now failing. A second start must fail, not hand back the
    // first key or a fixed one.
    no_random(HYBRID.start());
    no_random(HYBRID.start());
}

// ---- version ----

#[test]
fn the_hybrid_group_is_for_tls_1_3_only() {
    assert!(HYBRID.usable_for_version(ProtocolVersion::TLSv1_3));
    assert!(!HYBRID.usable_for_version(ProtocolVersion::TLSv1_2));
    assert!(X25519.usable_for_version(ProtocolVersion::TLSv1_2));
}
