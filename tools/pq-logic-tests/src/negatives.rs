// SPDX-License-Identifier: MPL-2.0
//! What must be refused: wrong lengths, wrong keys, wrong contexts, and any
//! altered byte. (Altered ML-KEM ciphertexts are in `differential` and in the
//! official decapsulation groups; malformed encodings are in `layout_oracle`.)

use pq_core::{Error, Secret, mldsa87, mldsa87::Hedge, mlkem768};

use crate::common::{Fixed, TestRng, big_stack, stack};

#[test]
fn mlkem768_wrong_lengths() {
    let (seed, ek) = mlkem768::keygen(&mut TestRng(21)).unwrap();
    let (ct, _) = mlkem768::encapsulate(&ek, &mut TestRng(22)).unwrap();
    for len in [0, 1, 1183, 1185, 1568, 2400] {
        let key = vec![0u8; len];
        assert_eq!(
            mlkem768::check_encapsulation_key(&key),
            Err(Error::InvalidLength)
        );
        let mut entropy = Fixed::new(&[0u8; 32]);
        assert_eq!(
            mlkem768::encapsulate(&key, &mut entropy).err(),
            Some(Error::InvalidLength)
        );
        assert_eq!(
            entropy.calls, 0,
            "randomness drawn for a key that was refused"
        );
    }
    assert_eq!(
        mlkem768::check_encapsulation_key(&ek[..1183]),
        Err(Error::InvalidLength)
    );
    for len in [0, 1, 1087, 1089, 768, 1568] {
        let mut wrong = ct.to_vec();
        wrong.resize(len, 0);
        assert_eq!(
            mlkem768::decapsulate(&seed, &wrong).err(),
            Some(Error::InvalidLength)
        );
    }
}

/// The wrong private key opens a ciphertext to a different secret, never to
/// an error and never to the real one.
#[test]
fn mlkem768_wrong_key_gives_another_secret() {
    let (seed, ek) = mlkem768::keygen(&mut TestRng(23)).unwrap();
    let (other, _) = mlkem768::keygen(&mut TestRng(24)).unwrap();
    let (ct, k) = mlkem768::encapsulate(&ek, &mut TestRng(25)).unwrap();
    assert_eq!(
        mlkem768::decapsulate(&seed, &ct).unwrap().as_bytes(),
        k.as_bytes()
    );
    let wrong = mlkem768::decapsulate(&other, &ct).unwrap();
    assert_ne!(wrong.as_bytes(), k.as_bytes());
    // Implicit rejection is a function of the key and the ciphertext.
    assert_eq!(
        mlkem768::decapsulate(&other, &ct).unwrap().as_bytes(),
        wrong.as_bytes()
    );
}

/// Every single-bit change to a ciphertext changes the secret.
#[test]
fn mlkem768_every_altered_ciphertext_byte_changes_the_secret() {
    let (seed, ek) = mlkem768::keygen(&mut TestRng(26)).unwrap();
    let (ct, k) = mlkem768::encapsulate(&ek, &mut TestRng(27)).unwrap();
    for position in 0..ct.len() {
        let mut altered = ct;
        altered[position] ^= 1 << (position % 8);
        let got = mlkem768::decapsulate(&seed, &altered).unwrap();
        assert_ne!(got.as_bytes(), k.as_bytes(), "byte {position}");
    }
}

#[test]
fn mldsa87_wrong_lengths_and_contexts() {
    big_stack(|| {
        let seed = Secret::from_bytes([31u8; 32]);
        let vk = mldsa87::verifying_key(stack(), &seed).unwrap();
        let sig = mldsa87::sign(stack(), &seed, b"m", b"ctx", Hedge::Deterministic).unwrap();
        mldsa87::verify(stack(), &vk, b"m", b"ctx", &sig).unwrap();

        for len in [0, 1, 2591, 2593, 1952, 1312] {
            let mut key = vk.to_vec();
            key.resize(len, 0);
            assert_eq!(
                mldsa87::verify(stack(), &key, b"m", b"ctx", &sig),
                Err(Error::InvalidLength)
            );
        }
        for len in [0, 1, 4626, 4628, 3309, 2420] {
            let mut wrong = sig.to_vec();
            wrong.resize(len, 0);
            assert_eq!(
                mldsa87::verify(stack(), &vk, b"m", b"ctx", &wrong),
                Err(Error::InvalidLength)
            );
        }

        let long = [0u8; 256];
        assert_eq!(
            mldsa87::verify(stack(), &vk, b"m", &long, &sig),
            Err(Error::ContextTooLong)
        );
        assert_eq!(
            mldsa87::sign(stack(), &seed, b"m", &long, Hedge::Deterministic).err(),
            Some(Error::ContextTooLong)
        );
        let mut entropy = Fixed::new(&[0u8; 32]);
        assert_eq!(
            mldsa87::sign(stack(), &seed, b"m", &long, Hedge::Random(&mut entropy)).err(),
            Some(Error::ContextTooLong)
        );
        assert_eq!(entropy.calls, 0);
        // 255 is the longest allowed.
        let sig255 =
            mldsa87::sign(stack(), &seed, b"m", &long[..255], Hedge::Deterministic).unwrap();
        mldsa87::verify(stack(), &vk, b"m", &long[..255], &sig255).unwrap();
    });
}

#[test]
fn mldsa87_wrong_key_message_or_context() {
    big_stack(|| {
        let seed = Secret::from_bytes([32u8; 32]);
        let vk = mldsa87::verifying_key(stack(), &seed).unwrap();
        let other = mldsa87::verifying_key(stack(), &Secret::from_bytes([33u8; 32])).unwrap();
        let sig =
            mldsa87::sign(stack(), &seed, b"message", b"context", Hedge::Deterministic).unwrap();
        let refused = Err(Error::InvalidSignature);

        mldsa87::verify(stack(), &vk, b"message", b"context", &sig).unwrap();
        assert_eq!(
            mldsa87::verify(stack(), &other, b"message", b"context", &sig),
            refused
        );
        assert_eq!(
            mldsa87::verify(stack(), &vk, b"messagf", b"context", &sig),
            refused
        );
        assert_eq!(
            mldsa87::verify(stack(), &vk, b"message!", b"context", &sig),
            refused
        );
        assert_eq!(
            mldsa87::verify(stack(), &vk, b"", b"context", &sig),
            refused
        );
        assert_eq!(
            mldsa87::verify(stack(), &vk, b"message", b"contexu", &sig),
            refused
        );
        assert_eq!(
            mldsa87::verify(stack(), &vk, b"message", b"", &sig),
            refused
        );
        // The context is bound with its length: moving bytes across the
        // boundary between context and message is a different statement.
        assert_eq!(
            mldsa87::verify(stack(), &vk, b"textmessage", b"con", &sig),
            refused
        );
        assert_eq!(
            mldsa87::verify(stack(), &vk, b"contextmessage", b"", &sig),
            refused
        );
        assert_eq!(
            mldsa87::verify(stack(), &vk, b"context", b"message", &sig),
            refused
        );
        // A verification key with one bit changed.
        for position in [0, 31, 32, 1000, 2591] {
            let mut key = vk;
            key[position] ^= 0x10;
            assert_eq!(
                mldsa87::verify(stack(), &key, b"message", b"context", &sig),
                refused
            );
        }
    });
}

/// One changed bit anywhere in a signature is refused: every byte of the
/// challenge hash and of the hint, and a spread of the response.
#[test]
fn mldsa87_every_altered_signature_region_is_refused() {
    big_stack(|| {
        let seed = Secret::from_bytes([34u8; 32]);
        let vk = mldsa87::verifying_key(stack(), &seed).unwrap();
        let sig = mldsa87::sign(stack(), &seed, b"message", b"", Hedge::Deterministic).unwrap();
        let positions = (0..64)
            .chain((64..4544).step_by(37))
            .chain([4543])
            .chain(4544..4627);
        let mut checked = 0;
        for position in positions {
            for bit in [0, 7] {
                let mut altered = sig;
                altered[position] ^= 1 << bit;
                assert_eq!(
                    mldsa87::verify(stack(), &vk, b"message", b"", &altered),
                    Err(Error::InvalidSignature),
                    "byte {position} bit {bit}"
                );
                checked += 1;
            }
        }
        assert!(checked > 500);
    });
}
