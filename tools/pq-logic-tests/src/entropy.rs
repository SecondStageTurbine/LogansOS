// SPDX-License-Identifier: MPL-2.0
//! A failing random source fails the operation, and each operation draws
//! exactly what its standard says, once.

use pq_core::{Entropy, EntropyError, Error, Secret, mldsa87, mldsa87::Hedge, mlkem768};

use crate::common::{Fixed, TestRng, big_stack, stack};

/// Fails on call number `fail_on` (counting from 1); before that it behaves
/// like `TestRng`.
struct FailsOn {
    inner: TestRng,
    fail_on: usize,
    calls: usize,
}

impl Entropy for FailsOn {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), EntropyError> {
        self.calls += 1;
        if self.calls >= self.fail_on {
            // A broken source may scribble before it reports failure.
            out.fill(0xee);
            return Err(EntropyError);
        }
        self.inner.fill(out)
    }
}

fn failing() -> FailsOn {
    FailsOn {
        inner: TestRng(1),
        fail_on: 1,
        calls: 0,
    }
}

#[test]
fn mlkem_keygen_fails_with_its_source() {
    let mut source = failing();
    assert_eq!(mlkem768::keygen(&mut source).err(), Some(Error::Entropy));
    assert_eq!(source.calls, 1);
}

#[test]
fn mlkem_encapsulate_fails_with_its_source() {
    let (_, ek) = mlkem768::keygen(&mut TestRng(2)).unwrap();
    let mut source = failing();
    assert_eq!(
        mlkem768::encapsulate(&ek, &mut source).err(),
        Some(Error::Entropy)
    );
    assert_eq!(source.calls, 1);
}

#[test]
fn mldsa_keygen_fails_with_its_source() {
    big_stack(|| {
        let mut source = failing();
        assert_eq!(
            mldsa87::keygen(stack(), &mut source).err(),
            Some(Error::Entropy)
        );
        assert_eq!(source.calls, 1);
    });
}

/// A hedged signature whose source fails is an error. It must not come back
/// as the deterministic signature.
#[test]
fn mldsa_hedged_sign_fails_with_its_source() {
    big_stack(|| {
        let seed = Secret::from_bytes([3u8; 32]);
        let mut source = failing();
        let result = mldsa87::sign(stack(), &seed, b"message", b"", Hedge::Random(&mut source));
        assert_eq!(result.err(), Some(Error::Entropy));
        assert_eq!(source.calls, 1);
    });
}

/// A source that runs dry part-way through a request fails it: nothing is
/// built from a short read.
#[test]
fn a_short_source_fails() {
    big_stack(|| {
        assert_eq!(
            mlkem768::keygen(&mut Fixed::new(&[5u8; 63])).err(),
            Some(Error::Entropy)
        );
        let (_, ek) = mlkem768::keygen(&mut TestRng(4)).unwrap();
        assert_eq!(
            mlkem768::encapsulate(&ek, &mut Fixed::new(&[5u8; 31])).err(),
            Some(Error::Entropy)
        );
        assert_eq!(
            mldsa87::keygen(stack(), &mut Fixed::new(&[5u8; 31])).err(),
            Some(Error::Entropy)
        );
        let seed = Secret::from_bytes([3u8; 32]);
        let mut short = Fixed::new(&[5u8; 31]);
        assert_eq!(
            mldsa87::sign(stack(), &seed, b"m", b"", Hedge::Random(&mut short)).err(),
            Some(Error::Entropy)
        );
    });
}

/// What each operation draws: one request, of the size its standard names.
#[test]
fn each_operation_draws_once_and_exactly() {
    big_stack(|| {
        let mut source = Fixed::new(&TestRng(6).vec(64));
        let (kem_seed, ek) = mlkem768::keygen(&mut source).unwrap();
        assert_eq!((source.calls, source.taken), (1, 64));

        let mut source = Fixed::new(&TestRng(7).vec(32));
        let (ct, k1) = mlkem768::encapsulate(&ek, &mut source).unwrap();
        assert_eq!((source.calls, source.taken), (1, 32));
        let k2 = mlkem768::decapsulate(&kem_seed, &ct).unwrap();
        assert_eq!(k1.as_bytes(), k2.as_bytes());

        let mut source = Fixed::new(&TestRng(8).vec(32));
        let (dsa_seed, vk) = mldsa87::keygen(stack(), &mut source).unwrap();
        assert_eq!((source.calls, source.taken), (1, 32));

        let mut source = Fixed::new(&TestRng(9).vec(32));
        let sig =
            mldsa87::sign(stack(), &dsa_seed, b"m", b"c", Hedge::Random(&mut source)).unwrap();
        assert_eq!((source.calls, source.taken), (1, 32));
        mldsa87::verify(stack(), &vk, b"m", b"c", &sig).unwrap();
    });
}

/// The randomness matters: different bytes give a different signature, and
/// the hedged signature is not the deterministic one.
#[test]
fn hedged_signatures_use_their_randomness() {
    big_stack(|| {
        let seed = Secret::from_bytes([3u8; 32]);
        let vk = mldsa87::verifying_key(stack(), &seed).unwrap();
        let a = mldsa87::sign(
            stack(),
            &seed,
            b"m",
            b"",
            Hedge::Random(&mut Fixed::new(&[1u8; 32])),
        )
        .unwrap();
        let b = mldsa87::sign(
            stack(),
            &seed,
            b"m",
            b"",
            Hedge::Random(&mut Fixed::new(&[2u8; 32])),
        )
        .unwrap();
        let d1 = mldsa87::sign(stack(), &seed, b"m", b"", Hedge::Deterministic).unwrap();
        let d2 = mldsa87::sign(stack(), &seed, b"m", b"", Hedge::Deterministic).unwrap();
        assert!(a != b && a != d1 && b != d1);
        assert!(d1 == d2);
        for sig in [a, b, d1] {
            mldsa87::verify(stack(), &vk, b"m", b"", &sig).unwrap();
        }
    });
}
