// SPDX-License-Identifier: MPL-2.0
//! The stack each operation uses, against the constants pq-core publishes.
//!
//! The userland main stack is 64 KiB. ML-KEM-768 has to fit it; ML-DSA-87
//! cannot, and its callers are told how large a thread stack to create. This
//! test measures on the host, with the same compiler and the workspace's
//! optimisation settings for the closure: each operation runs on a thread
//! whose unused stack was filled with a marker byte, and the deepest byte it
//! overwrote gives the peak. It fails when a measurement exceeds the
//! published constant, or when a constant is more than three times what is
//! needed.

use pq_core::mldsa87::{Hedge, StackBounds};
use pq_core::{Error, Secret, mldsa87, mlkem768};

use crate::common::{Fixed, TestRng, big_stack, set_stack, stack};

const THREAD_STACK: usize = 4 << 20;
/// How much of the thread's stack is painted and watched.
const WATCHED: usize = 3 << 20;
const MARK: u8 = 0xa5;

/// Fill `WATCHED` bytes below the caller's frame with the marker.
#[inline(never)]
fn paint(top: usize) {
    let low = top - WATCHED;
    // Stop short of this function's own frame.
    let here = std::hint::black_box(&low) as *const usize as usize;
    let mut address = low;
    while address < here - 512 {
        // SAFETY: [top - WATCHED, here) lies inside this thread's stack,
        // which is THREAD_STACK bytes and mapped, and below every live frame
        // but this one, which the 512-byte margin keeps clear of.
        unsafe { (address as *mut u8).write_volatile(MARK) };
        address += 1;
    }
}

/// The distance from `top` down to the deepest byte that no longer holds the
/// marker.
#[inline(never)]
fn deepest(top: usize) -> usize {
    let low = top - WATCHED;
    let mut address = low;
    // SAFETY: as in `paint`; this only reads.
    while address < top && unsafe { (address as *const u8).read_volatile() } == MARK {
        address += 1;
    }
    assert!(
        address > low + 4096,
        "the operation used the whole watched stack"
    );
    top - address
}

/// Peak stack, in bytes, of `operation` run on a fresh thread.
fn peak<T: Send + 'static>(operation: impl FnOnce() -> T + Send + 'static) -> (usize, T) {
    std::thread::Builder::new()
        .stack_size(THREAD_STACK)
        .spawn(move || {
            let anchor = 0u8;
            let top = std::hint::black_box(&anchor) as *const u8 as usize;
            // The watched region is mapped stack below this frame.
            set_stack(StackBounds::with_remaining(WATCHED));
            paint(top);
            let result = operation();
            (deepest(top), result)
        })
        .expect("spawn")
        .join()
        .expect("the measured thread panicked")
}

fn report(name: &str, used: usize, budget: usize) {
    println!(
        "stack {name}: {used} bytes ({} KiB), budget {} KiB",
        used / 1024,
        budget / 1024
    );
    assert!(
        used <= budget,
        "{name} used {used} bytes, over its {budget}-byte budget"
    );
}

#[test]
fn mlkem768_fits_the_userland_main_stack() {
    const USERLAND_MAIN_STACK: usize = 64 * 1024;
    const { assert!(mlkem768::STACK_BYTES < USERLAND_MAIN_STACK) };

    let (keygen, (seed, ek)) = peak(|| mlkem768::keygen(&mut TestRng(41)).unwrap());
    let (encap, (ct, k)) = peak(move || mlkem768::encapsulate(&ek, &mut TestRng(42)).unwrap());
    let (decap, k2) = peak(move || mlkem768::decapsulate(&seed, &ct).unwrap());
    assert_eq!(k.as_bytes(), k2.as_bytes());

    report("ML-KEM-768 keygen", keygen, mlkem768::STACK_BYTES);
    report("ML-KEM-768 encapsulate", encap, mlkem768::STACK_BYTES);
    report("ML-KEM-768 decapsulate", decap, mlkem768::STACK_BYTES);
    let most = keygen.max(encap).max(decap);
    assert!(
        mlkem768::STACK_BYTES <= 3 * most,
        "the ML-KEM budget is over three times the need"
    );
}

#[test]
fn mldsa87_stays_within_its_published_stack() {
    let (keygen, vk) =
        peak(|| mldsa87::verifying_key(stack(), &Secret::from_bytes([43u8; 32])).unwrap());
    let (sign, sig) = peak(|| {
        let seed = Secret::from_bytes([43u8; 32]);
        mldsa87::sign(
            stack(),
            &seed,
            b"message",
            b"context",
            Hedge::Random(&mut TestRng(44)),
        )
        .unwrap()
    });
    let (verify, ()) =
        peak(move || mldsa87::verify(stack(), &vk, b"message", b"context", &sig).unwrap());

    report("ML-DSA-87 keygen", keygen, mldsa87::STACK_BYTES);
    report("ML-DSA-87 sign", sign, mldsa87::STACK_BYTES);
    report("ML-DSA-87 verify", verify, mldsa87::STACK_BYTES_VERIFY);
    assert!(
        mldsa87::STACK_BYTES <= 3 * keygen.max(sign),
        "the ML-DSA budget is over three times the need"
    );
    assert!(
        mldsa87::STACK_BYTES_VERIFY <= 3 * verify,
        "the verify budget is over three times the need"
    );
    // The reason the constants exist: none of this fits a 64 KiB main stack.
    assert!(keygen.min(sign).min(verify) > 64 * 1024);
}

/// Every ML-DSA-87 operation refuses, before doing anything, when the
/// calling thread has less stack left than the operation's budget. This is
/// what stops a caller running it on the 64 KiB main stack: the error comes
/// back instead of a stack overflow.
#[test]
fn mldsa87_refuses_a_stack_below_its_budget() {
    big_stack(|| {
        let seed = Secret::from_bytes([45u8; 32]);
        let vk = mldsa87::verifying_key(stack(), &seed).unwrap();
        let sig = mldsa87::sign(stack(), &seed, b"m", b"", Hedge::Deterministic).unwrap();
        let too_small = Err(Error::StackTooSmall);

        // What a userland main thread has, at best.
        for bytes in [0, 4096, 64 * 1024, mldsa87::STACK_BYTES_VERIFY - 32 * 1024] {
            let small = StackBounds::with_remaining(bytes);
            let mut entropy = Fixed::new(&[1u8; 64]);
            assert_eq!(
                mldsa87::keygen(small, &mut entropy).err(),
                Some(Error::StackTooSmall)
            );
            assert_eq!(
                mldsa87::verifying_key(small, &seed).err(),
                Some(Error::StackTooSmall)
            );
            assert_eq!(
                mldsa87::sign(small, &seed, b"m", b"", Hedge::Random(&mut entropy)).err(),
                Some(Error::StackTooSmall)
            );
            assert_eq!(
                mldsa87::verify(small, &vk, b"m", b"", &sig),
                too_small,
                "{bytes} bytes"
            );
            assert_eq!(entropy.calls, 0, "randomness drawn before the stack check");
        }

        // Enough to verify is not enough to sign.
        let verify_only = StackBounds::with_remaining(mldsa87::STACK_BYTES_VERIFY + 32 * 1024);
        assert_eq!(mldsa87::verify(verify_only, &vk, b"m", b"", &sig), Ok(()));
        assert_eq!(
            mldsa87::sign(verify_only, &seed, b"m", b"", Hedge::Deterministic).err(),
            Some(Error::StackTooSmall)
        );
        assert_eq!(
            mldsa87::verifying_key(verify_only, &seed).err(),
            Some(Error::StackTooSmall)
        );

        // The full budget is enough for everything.
        let full = StackBounds::with_remaining(mldsa87::STACK_BYTES + 32 * 1024);
        assert!(mldsa87::sign(full, &seed, b"m", b"", Hedge::Deterministic).is_ok());
        assert!(mldsa87::keygen(full, &mut Fixed::new(&[1u8; 32])).is_ok());
    });
}

/// On a thread that really is too small, with truthful bounds, the calls
/// come back with the error and the thread ends normally. Without the check
/// this thread would overflow its stack.
#[test]
fn a_small_thread_gets_an_error_not_an_overflow() {
    const SMALL: usize = 128 * 1024;
    let (vk, sig) = big_stack(|| {
        let seed = Secret::from_bytes([46u8; 32]);
        (
            mldsa87::verifying_key(stack(), &seed).unwrap().to_vec(),
            mldsa87::sign(stack(), &seed, b"m", b"", Hedge::Deterministic)
                .unwrap()
                .to_vec(),
        )
    });
    let results = std::thread::Builder::new()
        .stack_size(SMALL)
        .spawn(move || {
            let bounds = StackBounds::with_remaining(SMALL - 16 * 1024);
            let seed = Secret::from_bytes([46u8; 32]);
            (
                mldsa87::sign(bounds, &seed, b"m", b"", Hedge::Deterministic).err(),
                mldsa87::verify(bounds, &vk, b"m", b"", &sig).err(),
                mldsa87::verifying_key(bounds, &seed).err(),
            )
        })
        .expect("spawn")
        .join()
        .expect("the small thread overflowed or panicked");
    let refused = Some(Error::StackTooSmall);
    assert_eq!(results, (refused, refused, refused));
}

/// The bounds measure the real stack: deeper frames have less left, and
/// bounds built from an address agree with bounds built from a size.
#[test]
fn stack_bounds_follow_the_stack() {
    #[inline(never)]
    fn deeper(bounds: StackBounds, levels: usize) -> usize {
        let pad = std::hint::black_box([0u8; 1024]);
        if levels == 0 {
            std::hint::black_box(pad[0]);
            bounds.remaining()
        } else {
            deeper(bounds, levels - 1) + usize::from(std::hint::black_box(pad[1]))
        }
    }
    let bounds = StackBounds::with_remaining(1 << 20);
    let here = bounds.remaining();
    assert!(here <= 1 << 20 && here > (1 << 20) - 4096, "{here}");
    let down = deeper(bounds, 16);
    assert!(
        down + 16 * 1024 <= here,
        "16 KiB of frames used {} bytes",
        here - down
    );

    let anchor = 0u8;
    let address = std::hint::black_box(&anchor) as *const u8 as usize;
    let by_address = StackBounds::from_lowest_address(address - 4096);
    assert!(by_address.remaining().abs_diff(4096) < 1024);
    // An address above the current frame means nothing is left, not a wrap.
    assert_eq!(StackBounds::from_lowest_address(usize::MAX).remaining(), 0);
}
