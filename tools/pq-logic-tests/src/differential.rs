// SPDX-License-Identifier: MPL-2.0
//! pq-core against a second implementation (fips203 / fips204), on inputs
//! neither was written against. Agreement here is evidence about the
//! arithmetic; the official vectors remain the oracle.

use fips203::ml_kem_768 as kem2;
use fips203::traits::{Decaps as _, Encaps as _, KeyGen as _, SerDes as _};
use fips204::ml_dsa_87 as dsa2;
use fips204::traits::{KeyGen as _, SerDes as _, Signer as _, Verifier as _};
use pq_core::{Secret, mldsa87, mldsa87::Hedge, mlkem768};

use crate::common::{Fixed, TestRng, big_stack, stack};

#[test]
fn mlkem768_agrees_with_the_second_implementation() {
    let mut rng = TestRng(0x6b65_6d37_3638);
    for round in 0..200 {
        let d: [u8; 32] = rng.bytes();
        let z: [u8; 32] = rng.bytes();
        let m: [u8; 32] = rng.bytes();
        let mut seed = [0u8; 64];
        seed[..32].copy_from_slice(&d);
        seed[32..].copy_from_slice(&z);

        let (seed, ek) = mlkem768::keygen(&mut Fixed::new(&seed)).unwrap();
        let (ek2, dk2) = kem2::KG::keygen_from_seed(d, z);
        assert_eq!(
            ek,
            ek2.clone().into_bytes(),
            "round {round}: encapsulation key"
        );

        let (ct, k) = mlkem768::encapsulate(&ek, &mut Fixed::new(&m)).unwrap();
        let (k2, ct2) = ek2.encaps_from_seed(&m);
        assert_eq!(ct, ct2.clone().into_bytes(), "round {round}: ciphertext");
        assert_eq!(
            *k.as_bytes(),
            k2.into_bytes(),
            "round {round}: shared secret"
        );

        // Each side opens the other's ciphertext.
        assert_eq!(
            mlkem768::decapsulate(&seed, &ct).unwrap().as_bytes(),
            k.as_bytes()
        );
        assert_eq!(dk2.try_decaps(&ct2).unwrap().into_bytes(), *k.as_bytes());

        // An altered ciphertext: both give the same implicit-rejection value,
        // and it is not the real secret.
        let mut altered = ct;
        altered[(rng.next() % 1088) as usize] ^= 1 << (rng.next() % 8);
        let ours = mlkem768::decapsulate(&seed, &altered).unwrap();
        let theirs = dk2
            .try_decaps(&kem2::CipherText::try_from_bytes(altered).unwrap())
            .unwrap()
            .into_bytes();
        assert_eq!(
            *ours.as_bytes(),
            theirs,
            "round {round}: implicit rejection"
        );
        assert_ne!(ours.as_bytes(), k.as_bytes());
    }
}

#[test]
fn mldsa87_agrees_with_the_second_implementation() {
    big_stack(|| {
        let mut rng = TestRng(0x0064_7361_3837);
        for round in 0..60 {
            let xi: [u8; 32] = rng.bytes();
            let rnd: [u8; 32] = rng.bytes();
            let message_len = (rng.next() % 300) as usize;
            let message = rng.vec(message_len);
            let context_len = match round % 4 {
                0 => 0,
                1 => 255,
                _ => (rng.next() % 256) as usize,
            };
            let context = rng.vec(context_len);

            let seed = Secret::from_bytes(xi);
            let vk = mldsa87::verifying_key(stack(), &seed).unwrap();
            let (vk2, sk2) = dsa2::KG::keygen_from_seed(&xi);
            assert_eq!(
                vk,
                vk2.clone().into_bytes(),
                "round {round}: verification key"
            );

            let hedged = mldsa87::sign(
                stack(),
                &seed,
                &message,
                &context,
                Hedge::Random(&mut Fixed::new(&rnd)),
            )
            .unwrap();
            let hedged2 = sk2.try_sign_with_seed(&rnd, &message, &context).unwrap();
            assert_eq!(hedged, hedged2, "round {round}: hedged signature");

            let det =
                mldsa87::sign(stack(), &seed, &message, &context, Hedge::Deterministic).unwrap();
            let det2 = sk2
                .try_sign_with_seed(&[0u8; 32], &message, &context)
                .unwrap();
            assert_eq!(det, det2, "round {round}: deterministic signature");

            // Each side accepts the other's signature, and both refuse the
            // same single-bit change.
            mldsa87::verify(stack(), &vk, &message, &context, &hedged2).unwrap();
            assert!(vk2.verify(&message, &hedged, &context));
            let mut altered = hedged;
            altered[(rng.next() % 4627) as usize] ^= 1 << (rng.next() % 8);
            assert!(mldsa87::verify(stack(), &vk, &message, &context, &altered).is_err());
            assert!(!vk2.verify(&message, &altered, &context));
        }
    });
}
