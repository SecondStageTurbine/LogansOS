// SPDX-License-Identifier: MPL-2.0
//! Links every pq-core operation into a freestanding executable, so the
//! build for a userland target is a real link and its size can be read.
//! Never run: `_start` only has to keep each operation reachable.

#![no_std]
#![no_main]

extern crate alloc;

use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicUsize, Ordering};

/// A bump allocator over a static arena: enough for a link probe.
struct Bump {
    arena: UnsafeCell<[u8; ARENA]>,
    next: AtomicUsize,
}

const ARENA: usize = 1 << 20;

// SAFETY: `next` hands out each byte range once; the arena is only reached
// through the pointers `alloc` returns.
unsafe impl Sync for Bump {}

// SAFETY: every returned block is inside the arena, aligned as asked, and
// never handed out twice; `dealloc` leaks, which a bump allocator may.
unsafe impl GlobalAlloc for Bump {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let base = self.arena.get() as usize;
        let mut at = self.next.load(Ordering::Relaxed);
        loop {
            let start = (base + at).next_multiple_of(layout.align()) - base;
            let end = start + layout.size();
            if end > ARENA {
                return core::ptr::null_mut();
            }
            match self
                .next
                .compare_exchange(at, end, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return (base + start) as *mut u8,
                Err(seen) => at = seen,
            }
        }
    }

    unsafe fn dealloc(&self, _: *mut u8, _: Layout) {}
}

#[global_allocator]
static HEAP: Bump = Bump {
    arena: UnsafeCell::new([0; ARENA]),
    next: AtomicUsize::new(0),
};

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {}
}

/// Where results go so the optimiser can't drop the work.
static SINK: AtomicUsize = AtomicUsize::new(0);

#[cfg(any(feature = "kem", feature = "dsa"))]
mod ops {
    use core::sync::atomic::Ordering;

    use pq_core::{Entropy, EntropyError};

    /// Not a random source: the probe is never run, and the bytes only have
    /// to be opaque to the optimiser.
    struct Opaque;

    impl Entropy for Opaque {
        fn fill(&mut self, out: &mut [u8]) -> Result<(), EntropyError> {
            let seed = super::SINK.load(Ordering::Relaxed) as u8;
            for (i, byte) in out.iter_mut().enumerate() {
                *byte = seed.wrapping_add(i as u8);
            }
            if seed == 0xff {
                Err(EntropyError)
            } else {
                Ok(())
            }
        }
    }

    fn keep(bytes: &[u8]) {
        let sum = bytes
            .iter()
            .fold(0usize, |a, b| a.wrapping_add(usize::from(*b)));
        super::SINK.fetch_add(sum, Ordering::Relaxed);
    }

    #[cfg(feature = "kem")]
    #[inline(never)]
    pub fn mlkem() -> Result<(), pq_core::Error> {
        use pq_core::mlkem768;
        let (seed, ek) = mlkem768::keygen(&mut Opaque)?;
        mlkem768::check_encapsulation_key(&ek)?;
        let (ct, k) = mlkem768::encapsulate(&ek, &mut Opaque)?;
        let k2 = mlkem768::decapsulate(&seed, &ct)?;
        keep(k.as_bytes());
        keep(k2.as_bytes());
        Ok(())
    }

    #[cfg(feature = "dsa")]
    #[inline(never)]
    pub fn mldsa() -> Result<(), pq_core::Error> {
        use pq_core::mldsa87::{self, Hedge, StackBounds};
        // The probe is never run; a real caller gets its bounds from the
        // kernel's description of the current thread.
        let stack = StackBounds::with_remaining(mldsa87::STACK_BYTES);
        let (seed, vk) = mldsa87::keygen(stack, &mut Opaque)?;
        let hedged = mldsa87::sign(stack, &seed, b"probe", b"ctx", Hedge::Random(&mut Opaque))?;
        let fixed = mldsa87::sign(stack, &seed, b"probe", b"ctx", Hedge::Deterministic)?;
        mldsa87::verify(stack, &vk, b"probe", b"ctx", &hedged)?;
        keep(&fixed);
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    // Keep the allocator linked in both configurations.
    let boxed = alloc::boxed::Box::new(SINK.load(Ordering::Relaxed));
    SINK.fetch_add(*boxed, Ordering::Relaxed);
    #[cfg(feature = "kem")]
    SINK.fetch_add(usize::from(ops::mlkem().is_err()), Ordering::Relaxed);
    #[cfg(feature = "dsa")]
    SINK.fetch_add(usize::from(ops::mldsa().is_err()), Ordering::Relaxed);
    loop {}
}
