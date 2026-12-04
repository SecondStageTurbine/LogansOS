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

use pq_core::{Secret, mldsa87, mldsa87::Hedge, mlkem768};

use crate::common::TestRng;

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
    let (keygen, vk) = peak(|| mldsa87::verifying_key(&Secret::from_bytes([43u8; 32])));
    let (sign, sig) = peak(|| {
        let seed = Secret::from_bytes([43u8; 32]);
        mldsa87::sign(
            &seed,
            b"message",
            b"context",
            Hedge::Random(&mut TestRng(44)),
        )
        .unwrap()
    });
    let (verify, ()) = peak(move || mldsa87::verify(&vk, b"message", b"context", &sig).unwrap());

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
