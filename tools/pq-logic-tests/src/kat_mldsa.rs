// SPDX-License-Identifier: MPL-2.0
//! ML-DSA-87: every case in the pinned ACVP groups.

use ml_dsa::{ExpandedSigningKey, MlDsa87, Signature, SigningKey, VerifyingKey};
use pq_core::{Secret, mldsa87, mldsa87::Hedge};
use rand_core::{TryCryptoRng, TryRng};
use serde_json::Value;

use crate::common::{Fixed, array, big_stack, cases, field, fixture, group, passed, stack};

// The backend deprecates its expanded-key encodings in favour of seeds; the
// official vectors that carry an expanded key still need them.
#[allow(deprecated)]
fn expanded_key(case: &Value) -> ExpandedSigningKey<MlDsa87> {
    let sk: [u8; 4896] = array(case, "sk");
    ExpandedSigningKey::<MlDsa87>::from_expanded(&sk.into())
}

/// Hands the backend the vector's `rnd`, for the cases pq-core can't run.
struct VectorRng(Fixed);

impl TryRng for VectorRng {
    type Error = core::convert::Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        unreachable!("the backend draws bytes")
    }
    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        unreachable!("the backend draws bytes")
    }
    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        pq_core::Entropy::fill(&mut self.0, dst).expect("the vector's rnd");
        Ok(())
    }
}
impl TryCryptoRng for VectorRng {}

#[test]
#[allow(deprecated)]
fn keygen_all_cases() {
    big_stack(|| {
        let doc = fixture("ML-DSA-keyGen-FIPS204");
        for case in cases(group(&doc, 3), 25) {
            let xi = field(case, "seed");
            let mut entropy = Fixed::new(&xi);
            let (seed, vk) = mldsa87::keygen(stack(), &mut entropy).expect("keygen");
            assert!(entropy.exhausted() && entropy.calls == 1);
            assert_eq!(vk.as_slice(), field(case, "pk"), "tc {}", case["tcId"]);
            assert_eq!(seed.as_bytes().as_slice(), xi);
            assert_eq!(mldsa87::verifying_key(stack(), &seed).unwrap(), vk);
            let sk = SigningKey::<MlDsa87>::from_seed(&(*seed.as_bytes()).into());
            assert_eq!(
                sk.expanded_key().to_expanded().as_slice(),
                field(case, "sk"),
                "tc {}: expanded private key",
                case["tcId"]
            );
        }
    });
}

/// External pure signing, the key given as a seed: through pq-core.
fn sign_external_seed_group(doc: &Value, tg: u64, hedged: bool) {
    let g = group(doc, tg);
    assert_eq!(g["keyFormat"], "seed");
    assert_eq!(g["signatureInterface"], "external");
    assert_eq!(g["deterministic"].as_bool(), Some(!hedged));
    let mut context_lengths = std::collections::BTreeSet::new();
    for case in cases(g, 15) {
        let seed = Secret::from_bytes(array(case, "seed"));
        let message = field(case, "message");
        let context = field(case, "context");
        context_lengths.insert(context.len());
        assert_eq!(
            mldsa87::verifying_key(stack(), &seed).unwrap().as_slice(),
            field(case, "pk")
        );
        let signature = if hedged {
            let mut entropy = Fixed::new(&field(case, "rnd"));
            let s = mldsa87::sign(
                stack(),
                &seed,
                &message,
                &context,
                Hedge::Random(&mut entropy),
            );
            assert!(entropy.exhausted() && entropy.calls == 1);
            s
        } else {
            mldsa87::sign(stack(), &seed, &message, &context, Hedge::Deterministic)
        }
        .expect("sign");
        assert_eq!(
            signature.as_slice(),
            field(case, "signature"),
            "tg {tg} tc {}",
            case["tcId"]
        );
        mldsa87::verify(stack(), &field(case, "pk"), &message, &context, &signature)
            .expect("verify");
    }
    assert!(context_lengths.contains(&0) && context_lengths.contains(&255));
}

/// External pure signing, the key given expanded: the backend signs, pq-core
/// verifies.
fn sign_external_expanded_group(doc: &Value, tg: u64, hedged: bool) {
    let g = group(doc, tg);
    assert_eq!(g["signatureInterface"], "external");
    assert_eq!(g["deterministic"].as_bool(), Some(!hedged));
    for case in cases(g, 15) {
        let key = expanded_key(case);
        let message = field(case, "message");
        let context = field(case, "context");
        let signature = if hedged {
            let mut rng = VectorRng(Fixed::new(&field(case, "rnd")));
            key.sign_randomized(&message, &context, &mut rng)
        } else {
            key.sign_deterministic(&message, &context)
        }
        .expect("sign");
        let signature = signature.encode();
        assert_eq!(
            signature.as_slice(),
            field(case, "signature"),
            "tg {tg} tc {}",
            case["tcId"]
        );
        mldsa87::verify(stack(), &field(case, "pk"), &message, &context, &signature)
            .expect("verify");
    }
}

/// The internal interface (no context, no domain prefix): backend only.
fn sign_internal_group(doc: &Value, tg: u64, hedged: bool, seed_format: bool) {
    let g = group(doc, tg);
    assert_eq!(g["signatureInterface"], "internal");
    assert_eq!(g["deterministic"].as_bool(), Some(!hedged));
    for case in cases(g, 15) {
        let key = if seed_format {
            let seed: [u8; 32] = array(case, "seed");
            ExpandedSigningKey::<MlDsa87>::from_seed(&seed.into())
        } else {
            expanded_key(case)
        };
        let rnd: [u8; 32] = if hedged { array(case, "rnd") } else { [0; 32] };
        let message = field(case, "message");
        let signature = key.sign_internal(&[&message], &rnd.into()).encode();
        assert_eq!(
            signature.as_slice(),
            field(case, "signature"),
            "tg {tg} tc {}",
            case["tcId"]
        );
        let vk: [u8; 2592] = array(case, "pk");
        let decoded = Signature::<MlDsa87>::decode(&signature).expect("decode");
        assert!(VerifyingKey::<MlDsa87>::decode(&vk.into()).verify_internal(&message, &decoded));
    }
}

#[test]
fn signing_all_cases_tr1() {
    big_stack(|| {
        let doc = fixture("ML-DSA-sigGen-FIPS204-tr1");
        sign_external_seed_group(&doc, 9, false);
        sign_external_seed_group(&doc, 33, true);
        sign_external_expanded_group(&doc, 11, false);
        sign_external_expanded_group(&doc, 35, true);
        sign_internal_group(&doc, 22, false, true);
        sign_internal_group(&doc, 24, false, false);
        sign_internal_group(&doc, 46, true, true);
        sign_internal_group(&doc, 48, true, false);
    });
}

#[test]
fn signing_all_cases() {
    big_stack(|| {
        let doc = fixture("ML-DSA-sigGen-FIPS204");
        sign_external_expanded_group(&doc, 5, false);
        sign_external_expanded_group(&doc, 17, true);
        sign_internal_group(&doc, 12, false, false);
        sign_internal_group(&doc, 24, true, false);
    });
}

#[test]
fn verification_all_cases() {
    big_stack(|| {
        let doc = fixture("ML-DSA-sigVer-FIPS204");
        let mut reasons = std::collections::BTreeSet::new();

        // External pure: through pq-core.
        for case in cases(group(&doc, 5), 15) {
            let result = mldsa87::verify(
                stack(),
                &field(case, "pk"),
                &field(case, "message"),
                &field(case, "context"),
                &field(case, "signature"),
            );
            assert_eq!(
                result.is_ok(),
                passed(case),
                "tc {}: {}",
                case["tcId"],
                case["reason"]
            );
            reasons.insert(case["reason"].as_str().unwrap().to_owned());
        }
        for needed in [
            "modified signature - z",
            "modified signature - hint",
            "modified message",
        ] {
            assert!(
                reasons.contains(needed),
                "group 5 has no case for: {needed}"
            );
        }
        assert!(reasons.iter().any(|r| r.starts_with("valid signature")));
        assert!(reasons.contains("modified signature - commitment"));

        // Internal interface: backend only.
        for case in cases(group(&doc, 12), 15) {
            let vk: [u8; 2592] = array(case, "pk");
            let sig: [u8; 4627] = array(case, "signature");
            let ok = Signature::<MlDsa87>::decode(&sig.into()).is_some_and(|s| {
                VerifyingKey::<MlDsa87>::decode(&vk.into())
                    .verify_internal(&field(case, "message"), &s)
            });
            assert_eq!(ok, passed(case), "tc {}: {}", case["tcId"], case["reason"]);
        }
    });
}
