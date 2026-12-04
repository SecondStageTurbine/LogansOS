// SPDX-License-Identifier: MPL-2.0
//! Entropy collection for the DRBG seed (D1), OT-122 / OT-123.
//!
//! - **RDRAND** runs only when CPUID.01H:ECX[30] says it exists (OT-122 (1):
//!   no #UD on a CPU without it), and a draw is usable only with CF = 1 and a
//!   value other than all-ones (OT-122 (2)).
//! - **`rng-jitter-seed` on** (the product image): RDRAND is self-tested and
//!   the jitter source ([`jitter`]) runs with its SP 800-90B health tests. The
//!   credit policy and the fail-closed verdict are `seed_logic`'s. The seed is
//!   SHA-256 over a domain tag, the jitter digest and the RDRAND words.
//! - **`rng-jitter-seed` off** (the kill-switch): today's construction, four
//!   RDRAND words XORed with four timer samples, RDRAND credited on every CPU.
//!   Only the two OT-122 fixes differ: a CPU without RDRAND, or an all-ones
//!   draw, now fails closed by name instead of faulting or being accepted.
//!
//! The RDRAND and RDTSC intrinsics are this module's only `unsafe`.

use core::arch::asm;

pub use super::seed_logic::FailClosed;
use super::seed_logic::{self, CpuInfo, JitterStatus, RdrandStatus, SeedInputs};

/// Number of RDRAND retries per word before declaring the draw failed.
const RDRAND_MAX_RETRIES: u32 = 10;

/// The CPU, from CPUID leaves 0 and 1 (both exist on every x86-64 CPU; the
/// max-leaf check is kept for form).
pub fn cpu_info() -> CpuInfo {
    let l0 = core::arch::x86_64::__cpuid(0);
    let leaf1 = if l0.eax >= 1 {
        let l1 = core::arch::x86_64::__cpuid(1);
        Some((l1.eax, l1.ecx))
    } else {
        None
    };
    CpuInfo::from_cpuid(l0.eax, l0.ebx, l0.edx, l0.ecx, leaf1)
}

/// Collect the 32 bytes the DRBG is seeded from, or the fail-closed verdict.
pub fn collect_entropy_32() -> Result<[u8; 32], FailClosed> {
    let cpu = cpu_info();
    #[cfg(feature = "rng-jitter-seed")]
    {
        seeded(cpu)
    }
    #[cfg(not(feature = "rng-jitter-seed"))]
    {
        legacy(cpu)
    }
}

/// The kill-switch path: the pre-OT-122 construction, plus the two fixes.
#[cfg(not(feature = "rng-jitter-seed"))]
fn legacy(cpu: CpuInfo) -> Result<[u8; 32], FailClosed> {
    let fail = |rdrand| FailClosed {
        inputs: SeedInputs {
            cpu,
            rdrand,
            jitter: JitterStatus::Disabled,
        },
    };
    if !cpu.rdrand {
        return Err(fail(RdrandStatus::Absent));
    }
    let mut buf = [0u8; 32];
    for i in 0..4 {
        let word = rdrand_u64().ok_or_else(|| fail(RdrandStatus::DrawFailed))?;
        buf[i * 8..i * 8 + 8].copy_from_slice(&word.to_le_bytes());
    }
    // Mix in timer-jitter (XOR fold), as before.
    let jitter = [
        timer_jitter_64(),
        timer_jitter_64(),
        timer_jitter_64(),
        timer_jitter_64(),
    ];
    for i in 0..32 {
        buf[i] ^= jitter[i / 8].to_le_bytes()[i % 8];
    }
    Ok(buf)
}

/// The `rng-jitter-seed` path.
#[cfg(feature = "rng-jitter-seed")]
fn seeded(cpu: CpuInfo) -> Result<[u8; 32], FailClosed> {
    use sha2::Digest;

    // RDRAND: self-test, then four words for the seed material.
    let mut rd_words = [0u64; 4];
    let rdrand = if !cpu.rdrand || cfg!(feature = "rng-fail-closed-witness") {
        RdrandStatus::Absent
    } else {
        let mut draws = [None; seed_logic::RDRAND_SELFTEST_DRAWS];
        for d in draws.iter_mut() {
            *d = rdrand_u64();
        }
        let mut status = seed_logic::rdrand_selftest(&draws);
        if status == RdrandStatus::Ok {
            for w in rd_words.iter_mut() {
                match rdrand_u64() {
                    Some(v) => *w = v,
                    None => status = RdrandStatus::DrawFailed,
                }
            }
        }
        if status != RdrandStatus::Ok {
            rd_words = [0; 4];
        }
        status
    };

    let (jitter_status, jitter_digest, stats) = if cfg!(feature = "rng-fail-closed-witness") {
        (JitterStatus::Disabled, [0u8; 32], jitter::Stats::default())
    } else {
        jitter::collect()
    };

    let inputs = SeedInputs {
        cpu,
        rdrand,
        jitter: jitter_status,
    };
    crate::serial_println!(
        "[ kernel ] rng: cpu={} family={:#x} rdrand={} credited={} jitter={} gcd={} samples={} stuck={} rct_max={} apt_max={} attempts={}",
        cpu.vendor.name(),
        cpu.family,
        rdrand.name(),
        rdrand == RdrandStatus::Ok && seed_logic::rdrand_credited(&cpu),
        match jitter_status {
            JitterStatus::Ok => "ok",
            JitterStatus::Disabled => "disabled",
            JitterStatus::NoTimer => "no-timer",
            JitterStatus::Failed(_) | JitterStatus::Starved { .. } => "FAIL",
        },
        stats.gcd,
        stats.samples,
        stats.stuck,
        stats.rct_max,
        stats.apt_max,
        stats.attempts,
    );
    seed_logic::seed_decision(inputs)?;

    // Every source goes into the hash; only credited ones were counted.
    let mut h = sha2::Sha256::new();
    h.update(b"LogansOS rng seed v1");
    h.update(jitter_digest);
    for w in rd_words {
        h.update(w.to_le_bytes());
    }
    Ok(h.finalize().into())
}

/// Single 64-bit RDRAND draw with up to `RDRAND_MAX_RETRIES` attempts. Call
/// only when CPUID.01H:ECX[30] is set.
///
/// SAFETY: `rdrand` is a CPU instruction that writes to the destination
/// register and sets the carry flag when the value is valid (Intel SDM Vol. 2,
/// RDRAND: "CF=1 indicates that the data in the destination is valid";
/// CF=0 means no data was available and the destination is zero). No memory
/// or stack access. The caller checked the CPUID bit, so it cannot #UD.
fn rdrand_u64() -> Option<u64> {
    for _ in 0..RDRAND_MAX_RETRIES {
        let val: u64;
        let cf: u8;
        unsafe {
            asm!(
                "rdrand {val}",
                "setc {cf}",
                val = out(reg) val,
                cf = out(reg_byte) cf,
                // Not `preserves_flags`: RDRAND writes CF and clears the rest.
                options(nomem, nostack)
            );
        }
        if seed_logic::rdrand_word_ok(cf, val) {
            return Some(val);
        }
    }
    None
}

/// `lfence; rdtsc`.
///
/// SAFETY: reads the TSC into EDX:EAX only. No memory side effects.
#[inline]
fn rdtsc() -> u64 {
    let t: u64;
    unsafe {
        asm!(
            "lfence",
            "rdtsc",
            "shl rdx, 32",
            "or rax, rdx",
            out("rax") t,
            out("rdx") _,
            options(nomem, nostack)
        );
    }
    t
}

/// The kill-switch path's timer sample, unchanged: two back-to-back TSC reads
/// XORed. (Its "variable delay" never ran; see the THINK §2 row 17. Kept as
/// is so the kill-switch stays the previous layer.)
#[cfg(not(feature = "rng-jitter-seed"))]
#[inline]
fn timer_jitter_64() -> u64 {
    let before = rdtsc();
    let iterations = (before & 0xFF) as usize + 1;
    core::hint::black_box(iterations);
    let after = rdtsc();
    before ^ after
}

/// The jitter source: CPU timing variation over a memory-access loop, after
/// jitterentropy-library's design (see `seed_logic`).
#[cfg(feature = "rng-jitter-seed")]
mod jitter {
    use sha2::Digest;

    use super::super::seed_logic::{
        self, Health, JitterStatus, MAX_ATTEMPTS, SAMPLE_BUDGET, SAMPLES_PER_SEED, STARTUP_SAMPLES,
        Sample,
    };
    use super::rdtsc;

    /// The memory the access loop walks: larger than a cache line set's
    /// worth of strides, small enough for the boot stack.
    const MEM_BYTES: usize = 2048;
    /// Stride between accesses (a prime multiple of the line size, minus one,
    /// so successive accesses land on different lines and offsets).
    const STRIDE: usize = 7 * 64 - 1;

    #[derive(Clone, Copy, Debug, Default)]
    pub struct Stats {
        pub gcd: u64,
        pub samples: u32,
        pub stuck: u32,
        pub rct_max: u32,
        pub apt_max: u32,
        pub attempts: u32,
    }

    /// The noise loop: a timer-dependent number of read-modify-writes over
    /// `mem`, through volatile accesses so none is optimised away.
    fn noise(mem: &mut [u8; MEM_BYTES], pos: &mut usize, seed: u64) {
        let count = 64 + (seed & 0x7f) as usize;
        for _ in 0..count {
            *pos = (*pos + STRIDE) % MEM_BYTES;
            let p = &mut mem[*pos] as *mut u8;
            // SAFETY: `p` points into `mem`, which this function borrows
            // mutably; volatile only to keep the access.
            unsafe { p.write_volatile(p.read_volatile().wrapping_add(1)) };
        }
    }

    /// One raw delta: run the noise loop, then the TSC difference.
    fn delta(mem: &mut [u8; MEM_BYTES], pos: &mut usize, prev: &mut u64) -> u64 {
        noise(mem, pos, *prev);
        let now = rdtsc();
        let d = now.wrapping_sub(*prev);
        *prev = now;
        d
    }

    /// Collect one credited 256-bit digest, or the reason it failed.
    pub fn collect() -> (JitterStatus, [u8; 32], Stats) {
        let mut mem = [0u8; MEM_BYTES];
        let mut pos = 0usize;
        let mut prev = rdtsc();
        let mut stats = Stats::default();

        // The timer's step: GCD of the start-up deltas. A timer that never
        // moves gives no source at all.
        let mut g = 0u64;
        for _ in 0..STARTUP_SAMPLES {
            g = seed_logic::gcd(g, delta(&mut mem, &mut pos, &mut prev));
        }
        stats.gcd = g;
        if g == 0 {
            return (JitterStatus::NoTimer, [0; 32], stats);
        }

        let mut last = JitterStatus::Disabled;
        for attempt in 1..=MAX_ATTEMPTS {
            stats.attempts = attempt;
            let mut health = Health::new();
            let mut hash = sha2::Sha256::new();
            hash.update(b"LogansOS jitter v1");
            // SP 800-90B start-up test: tested, then discarded.
            let mut failed = None;
            for _ in 0..STARTUP_SAMPLES {
                if let Err(f) = health.insert(delta(&mut mem, &mut pos, &mut prev) / g) {
                    failed = Some(f);
                    break;
                }
            }
            let mut good = 0u32;
            let mut total = 0u32;
            if failed.is_none() {
                while good < SAMPLES_PER_SEED && total < SAMPLE_BUDGET {
                    let raw = delta(&mut mem, &mut pos, &mut prev);
                    total += 1;
                    // Every delta is hashed (with its raw low bits); only
                    // good ones are credited.
                    hash.update(raw.to_le_bytes());
                    match health.insert(raw / g) {
                        Ok(Sample::Good) => good += 1,
                        Ok(_) => {}
                        Err(f) => {
                            failed = Some(f);
                            break;
                        }
                    }
                }
            }
            stats.samples = total;
            stats.stuck = health.stuck;
            stats.rct_max = health.rct_max;
            stats.apt_max = health.apt_max;
            match failed {
                Some(f) => {
                    last = JitterStatus::Failed(f);
                    if f.permanent() {
                        break;
                    }
                }
                None if good < SAMPLES_PER_SEED => {
                    last = JitterStatus::Starved { good, total };
                }
                None => return (JitterStatus::Ok, hash.finalize().into(), stats),
            }
        }
        (last, [0; 32], stats)
    }
}
