// SPDX-License-Identifier: MPL-2.0
//! ML-KEM-768: every case in the pinned ACVP groups.

// The backend deprecates its expanded-key encodings in favour of seeds; the
// official vectors that carry an expanded key still need them.
#[allow(deprecated)]
use ml_kem::ExpandedKeyEncoding;
use ml_kem::{DecapsulationKey768, kem::Decapsulate};
use pq_core::{Error, Secret, mlkem768};

use crate::common::{Fixed, array, cases, field, fixture, group, passed};

fn seed(case: &serde_json::Value) -> Secret<64> {
    let mut seed = [0u8; 64];
    seed[..32].copy_from_slice(&field(case, "d"));
    seed[32..].copy_from_slice(&field(case, "z"));
    Secret::from_bytes(seed)
}

#[allow(deprecated)]
fn expanded(case: &serde_json::Value) -> Result<DecapsulationKey768, ml_kem::InvalidKey> {
    let dk: [u8; 2400] = array(case, "dk");
    DecapsulationKey768::from_expanded_bytes(&dk.into())
}

#[test]
#[allow(deprecated)]
fn keygen_all_cases() {
    let doc = fixture("ML-KEM-keyGen-FIPS203");
    for case in cases(group(&doc, 2), 25) {
        let mut input = field(case, "d");
        input.extend(field(case, "z"));
        let mut entropy = Fixed::new(&input);
        let (seed, ek) = mlkem768::keygen(&mut entropy).expect("keygen");
        assert!(entropy.exhausted() && entropy.calls == 1);
        assert_eq!(ek.as_slice(), field(case, "ek"), "tc {}", case["tcId"]);
        assert_eq!(seed.as_bytes().as_slice(), input);
        assert_eq!(mlkem768::encapsulation_key(&seed), ek);
        // The expanded decapsulation key is not part of pq-core's interface;
        // the backend derives the official bytes from the same seed.
        let dk = DecapsulationKey768::from_seed((*seed.as_bytes()).into());
        assert_eq!(dk.to_expanded_bytes().as_slice(), field(case, "dk"));
    }
}

fn encapsulation_group(name: &str, tg: u64) {
    let doc = fixture(name);
    for case in cases(group(&doc, tg), 25) {
        let mut entropy = Fixed::new(&field(case, "m"));
        let (c, k) = mlkem768::encapsulate(&field(case, "ek"), &mut entropy).expect("encapsulate");
        assert!(entropy.exhausted() && entropy.calls == 1);
        assert_eq!(c.as_slice(), field(case, "c"), "{name} tc {}", case["tcId"]);
        assert_eq!(k.as_bytes().as_slice(), field(case, "k"));
    }
}

#[test]
fn encapsulation_all_cases() {
    encapsulation_group("ML-KEM-encapDecap-FIPS203", 2);
    encapsulation_group("ML-KEM-encapDecap-FIPS203-tr1", 8);
}

/// tr1 group 3: the key is given as a seed, so the case runs through pq-core.
/// It mixes valid ciphertexts with altered ones; for both the expected `k`
/// is what decapsulation returns (the implicit-rejection value when altered).
#[test]
fn decapsulation_from_seed_all_cases() {
    let doc = fixture("ML-KEM-encapDecap-FIPS203-tr1");
    let mut reasons = std::collections::BTreeSet::new();
    for case in cases(group(&doc, 3), 15) {
        let seed = seed(case);
        assert_eq!(
            mlkem768::encapsulation_key(&seed).as_slice(),
            field(case, "ek")
        );
        let k = mlkem768::decapsulate(&seed, &field(case, "c")).expect("decapsulate");
        assert_eq!(
            k.as_bytes().as_slice(),
            field(case, "k"),
            "tc {}",
            case["tcId"]
        );
        reasons.insert(case["reason"].as_str().unwrap().to_owned());
    }
    assert!(
        reasons.len() > 1,
        "the group should mix valid and altered: {reasons:?}"
    );
}

/// The groups that give only the expanded key run against the backend.
fn decapsulation_expanded_group(name: &str, tg: u64, count: usize) {
    let doc = fixture(name);
    for case in cases(group(&doc, tg), count) {
        let dk = expanded(case).expect("a valid expanded key");
        let c: [u8; 1088] = array(case, "c");
        let k = dk.decapsulate(&c.into());
        assert_eq!(k.as_slice(), field(case, "k"), "{name} tc {}", case["tcId"]);
    }
}

#[test]
fn decapsulation_from_expanded_key_all_cases() {
    decapsulation_expanded_group("ML-KEM-encapDecap-FIPS203", 5, 10);
    decapsulation_expanded_group("ML-KEM-encapDecap-FIPS203-tr1", 4, 27);
}

fn encapsulation_key_check_group(name: &str, tg: u64) {
    let doc = fixture(name);
    let mut seen = [false; 2];
    for case in cases(group(&doc, tg), 10) {
        let result = mlkem768::check_encapsulation_key(&field(case, "ek"));
        let want = if passed(case) {
            Ok(())
        } else {
            Err(Error::InvalidKey)
        };
        assert_eq!(
            result, want,
            "{name} tc {}: {}",
            case["tcId"], case["reason"]
        );
        // A key that fails the check is refused by encapsulate before any
        // randomness is drawn.
        if !passed(case) {
            let mut entropy = Fixed::new(&[0u8; 32]);
            assert_eq!(
                mlkem768::encapsulate(&field(case, "ek"), &mut entropy).err(),
                Some(Error::InvalidKey)
            );
            assert_eq!(entropy.calls, 0);
        }
        seen[usize::from(passed(case))] = true;
    }
    assert_eq!(
        seen,
        [true, true],
        "{name} group {tg} should hold both outcomes"
    );
}

#[test]
fn encapsulation_key_check_all_cases() {
    encapsulation_key_check_group("ML-KEM-encapDecap-FIPS203", 10);
    encapsulation_key_check_group("ML-KEM-encapDecap-FIPS203-tr1", 11);
}

fn decapsulation_key_check_group(name: &str, tg: u64) {
    let doc = fixture(name);
    let mut seen = [false; 2];
    for case in cases(group(&doc, tg), 10) {
        assert_eq!(
            expanded(case).is_ok(),
            passed(case),
            "{name} tc {}: {}",
            case["tcId"],
            case["reason"]
        );
        seen[usize::from(passed(case))] = true;
    }
    assert_eq!(seen, [true, true]);
}

#[test]
fn decapsulation_key_check_all_cases() {
    decapsulation_key_check_group("ML-KEM-encapDecap-FIPS203", 9);
    decapsulation_key_check_group("ML-KEM-encapDecap-FIPS203-tr1", 14);
}
