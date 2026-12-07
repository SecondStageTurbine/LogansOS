// SPDX-License-Identifier: MPL-2.0
//! OT-128 C0: the measurement probe for the Zenbook run
//! (`docs/NOTE-2026-12-07-ot128-c0-probe.md`).
//!
//! Default-off feature `arthur-perf-probe`, refused with `product`. At boot,
//! after the APs are online, it prints:
//! - `perf_probe cpus`: each online CPU's core type (CPUID leaf `0x1A`);
//! - `perf_probe bw`: streaming-read GB/s at 1, 4, 8 and 16 threads, and on
//!   one CPU of each core type;
//! - `perf_probe vnni`: the `vpdpbusd` (AVX-VNNI) rate on one CPU of each core
//!   type, or why it can't run.
//!
//! Per-CPU work runs as [`super::par_matmul::run_probe`] partitions: unit `u`
//! is meant for CPU `u`. Every line names the CPU each unit actually ran on and
//! counts the units that didn't run where meant (`moved=`): a unit the BSP
//! stole, or a whole job that fell back to one thread, serializes the figure.
//! Numbers are integers (hundredths of GB/s, millions of operations), so the
//! probe needs no float formatting.

#[cfg(feature = "product")]
compile_error!("arthur-perf-probe is a measurement build and can't be part of a product image");

extern crate alloc;

use alloc::vec::Vec;
use core::arch::x86_64::{__cpuid, __cpuid_count, _rdtsc};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::par_matmul::{PROBE_OUT_WORDS, ProbeKernel, run_probe};
use crate::serial_println;

/// A CPU's hybrid identity: CPUID leaf `0x1A` EAX, the core type in bits 31:24
/// (`0x40` Core = P, `0x20` Atom = E or LP-E) and the native model ID in bits
/// 23:0, which tells an E core from an LP-E core. This value: the leaf isn't
/// there, or reads zero.
pub const CORE_TYPE_UNKNOWN: u32 = 0xFF00_0000;

/// Bandwidth buffer: this many blocks of `BW_BLOCK_ORDER` (16 MiB each, 256 MiB
/// in all: far beyond any last-level cache).
const BW_BLOCKS: usize = 16;
const BW_BLOCK_ORDER: usize = 12;
const BW_BLOCK_BYTES: usize = 4096 << BW_BLOCK_ORDER;
/// Thread counts for the all-core bandwidth runs (clamped to the online CPUs).
const BW_THREADS: [usize; 4] = [1, 4, 8, 16];
/// `vpdpbusd` iterations per VNNI run (8 independent chains each).
const VNNI_ITERS: u64 = 20_000_000;

static DONE: AtomicBool = AtomicBool::new(false);
static ONLINE: AtomicUsize = AtomicUsize::new(0);
static IDENTIFIED: AtomicUsize = AtomicUsize::new(0);
static TYPES: AtomicUsize = AtomicUsize::new(0);
static BW_ROWS: AtomicUsize = AtomicUsize::new(0);
static VNNI_ROWS: AtomicUsize = AtomicUsize::new(0);
static ERRORS: AtomicUsize = AtomicUsize::new(0);

/// What the boot probe covered, for the QEMU scenario.
pub struct Summary {
    pub done: bool,
    pub online: usize,
    /// Units the identify pass recorded.
    pub identified: usize,
    /// Distinct core types seen.
    pub types: usize,
    /// `perf_probe bw` result rows (thread counts, then one per core type).
    pub bw_rows: usize,
    /// `perf_probe vnni` result rows (a rate, or `vnni=absent`).
    pub vnni_rows: usize,
    /// `error=` rows.
    pub errors: usize,
}

pub fn summary() -> Summary {
    Summary {
        done: DONE.load(Ordering::Acquire),
        online: ONLINE.load(Ordering::Relaxed),
        identified: IDENTIFIED.load(Ordering::Relaxed),
        types: TYPES.load(Ordering::Relaxed),
        bw_rows: BW_ROWS.load(Ordering::Relaxed),
        vnni_rows: VNNI_ROWS.load(Ordering::Relaxed),
        errors: ERRORS.load(Ordering::Relaxed),
    }
}

fn count(c: &AtomicUsize) {
    c.fetch_add(1, Ordering::Relaxed);
}

/// This CPU's hybrid identity (see [`CORE_TYPE_UNKNOWN`]).
pub fn core_type() -> u32 {
    if __cpuid(0).eax < 0x1A {
        return CORE_TYPE_UNKNOWN;
    }
    let eax = __cpuid_count(0x1A, 0).eax;
    if eax == 0 { CORE_TYPE_UNKNOWN } else { eax }
}

fn type_name(t: u32) -> &'static str {
    match t >> 24 {
        0x40 => "P",
        0x20 => "E",
        0xFF => "?",
        _ => "other",
    }
}

/// The native model ID (leaf `0x1A` EAX[23:0]).
fn native(t: u32) -> u32 {
    t & 0x00FF_FFFF
}

#[inline]
fn tsc() -> u64 {
    // SAFETY: RDTSC is unprivileged and has no memory effect.
    unsafe { _rdtsc() }
}

/// Run one unit of `kernel`; `rank` is the unit's index among the active ones
/// and `active` their count. Returns `(start, end)` TSC stamps, or `(0, 0)`
/// for a kernel this CPU can't run (VNNI absent).
pub(super) fn run_unit(kernel: ProbeKernel, rank: usize, active: usize) -> (u64, u64) {
    match kernel {
        ProbeKernel::Identify => (0, 0),
        ProbeKernel::StreamRead {
            table_ptr,
            blocks,
            block_bytes,
        } => {
            if active == 0 {
                return (0, 0);
            }
            // Unit `rank` reads blocks rank, rank + active, rank + 2*active, …
            // SAFETY: `table_ptr` is the caller's live table of `blocks`
            // direct-mapped block addresses for the job's duration.
            let table = unsafe { core::slice::from_raw_parts(table_ptr as *const usize, blocks) };
            let start = tsc();
            let mut sum = 0u64;
            let mut b = rank;
            while b < blocks {
                // SAFETY: each block is `block_bytes` of mapped, owned memory.
                let words =
                    unsafe { core::slice::from_raw_parts(table[b] as *const u64, block_bytes / 8) };
                sum = sum.wrapping_add(read_sum(words));
                b += active;
            }
            let end = tsc();
            core::hint::black_box(sum);
            (start, end)
        }
        ProbeKernel::Vnni { iters } => {
            if !vnni_runnable() {
                return (0, 0);
            }
            let start = tsc();
            // SAFETY: `vnni_runnable` checked AVX2, OSXSAVE, XCR0 YMM and the
            // AVX-VNNI CPUID bit on this CPU.
            let acc = unsafe { vnni_loop(iters) };
            let end = tsc();
            core::hint::black_box(acc);
            (start, end)
        }
    }
}

/// Four independent accumulators, so the loop is load-bound, not add-bound.
fn read_sum(words: &[u64]) -> u64 {
    let (mut a, mut b, mut c, mut d) = (0u64, 0u64, 0u64, 0u64);
    let mut chunks = words.chunks_exact(4);
    for w in &mut chunks {
        a = a.wrapping_add(w[0]);
        b = b.wrapping_add(w[1]);
        c = c.wrapping_add(w[2]);
        d = d.wrapping_add(w[3]);
    }
    for &w in chunks.remainder() {
        a = a.wrapping_add(w);
    }
    a ^ b ^ c ^ d
}

/// Whether this CPU can run `vpdpbusd` (VEX): CPUID AVX + OSXSAVE, XCR0 XMM and
/// YMM enabled, leaf 7 subleaf 1 present, and its AVX-VNNI bit.
pub fn vnni_runnable() -> bool {
    vnni_state().0.is_none()
}

/// Why `vpdpbusd` can't run here (`None`: it can), with leaf 1 ECX, leaf 7.1
/// EAX and XCR0 as far as they were read (0 past the failing check).
fn vnni_state() -> (Option<&'static str>, u32, u32, u64) {
    const OSXSAVE: u32 = 1 << 27;
    const AVX: u32 = 1 << 28;
    let ecx1 = __cpuid(1).ecx;
    if ecx1 & AVX == 0 {
        return (Some("no_avx"), ecx1, 0, 0);
    }
    if ecx1 & OSXSAVE == 0 {
        return (Some("no_osxsave"), ecx1, 0, 0);
    }
    // SAFETY: CPUID reported OSXSAVE, so XGETBV is valid.
    let xcr0 = unsafe { core::arch::x86_64::_xgetbv(0) };
    if xcr0 & 0b110 != 0b110 {
        return (Some("xcr0_no_ymm"), ecx1, 0, xcr0);
    }
    if __cpuid(0).eax < 7 || __cpuid_count(7, 0).eax < 1 {
        return (Some("no_leaf7_1"), ecx1, 0, xcr0);
    }
    let eax71 = __cpuid_count(7, 1).eax;
    if eax71 & (1 << 4) == 0 {
        return (Some("no_avx_vnni"), ecx1, eax71, xcr0);
    }
    (None, ecx1, eax71, xcr0)
}

/// `iters` rounds of eight independent `vpdpbusd` chains: 8 x 32 byte
/// multiply-adds per round.
#[target_feature(enable = "avx2,avxvnni")]
unsafe fn vnni_loop(iters: u64) -> i32 {
    use core::arch::x86_64::{
        _mm256_add_epi32, _mm256_dpbusd_avx_epi32, _mm256_extract_epi32, _mm256_set1_epi8,
        _mm256_setzero_si256,
    };
    let a = _mm256_set1_epi8(3);
    let b = _mm256_set1_epi8(-2);
    let mut acc = [_mm256_setzero_si256(); 8];
    for _ in 0..iters {
        for x in &mut acc {
            *x = _mm256_dpbusd_avx_epi32(*x, a, b);
        }
    }
    let mut total = acc[0];
    for x in &acc[1..] {
        total = _mm256_add_epi32(total, *x);
    }
    _mm256_extract_epi32::<0>(total)
}

/// One probe job's units: `(start, end, cpu, core type)` each.
struct Units {
    words: Vec<f32>,
}

impl Units {
    fn run(kernel: ProbeKernel, units: usize, mask: u64) -> Option<Self> {
        let mut words = Vec::new();
        words.try_reserve_exact(units * PROBE_OUT_WORDS).ok()?;
        words.resize(units * PROBE_OUT_WORDS, 0.0);
        run_probe(kernel, units, mask, &mut words).ok()?;
        Some(Self { words })
    }

    fn get(&self, u: usize) -> (u64, u64, u32, u32) {
        let w = &self.words[u * PROBE_OUT_WORDS..(u + 1) * PROBE_OUT_WORDS];
        let word = |i: usize| w[i].to_bits();
        (
            u64::from(word(0)) | (u64::from(word(1)) << 32),
            u64::from(word(2)) | (u64::from(word(3)) << 32),
            word(4),
            word(5),
        )
    }
}

/// The probe, once, at boot (after the APs are online).
pub fn run_at_boot() {
    let online = crate::arch::x86_64::smp::online_cpu_count().clamp(1, 64);
    let hz = crate::ai::forward_perf::tsc_hz();
    ONLINE.store(online, Ordering::Relaxed);
    serial_println!("perf_probe start online={} tsc_hz={}", online, hz);

    // Identify: each CPU's core type, read on that CPU.
    let Some(ident) = Units::run(ProbeKernel::Identify, online, u64::MAX >> (64 - online)) else {
        count(&ERRORS);
        serial_println!("perf_probe cpus error=identify");
        return;
    };
    let mut types = [CORE_TYPE_UNKNOWN; 64];
    let mut moved = 0;
    for (u, slot) in types.iter_mut().enumerate().take(online) {
        let (_, _, cpu, t) = ident.get(u);
        *slot = t;
        if cpu as usize != u {
            moved += 1;
        }
    }
    let mut line = alloc::string::String::new();
    for t in types.iter().take(online) {
        line.push_str(type_name(*t));
    }
    IDENTIFIED.store(online, Ordering::Relaxed);
    TYPES.store(one_per_type(&types[..online]).len(), Ordering::Relaxed);
    serial_println!(
        "perf_probe cpus n={} types={} moved={}",
        online,
        line,
        moved
    );

    bandwidth(online, &types[..online], hz);
    vnni(&types[..online], hz);
    serial_println!("perf_probe done errors={}", ERRORS.load(Ordering::Relaxed));
    DONE.store(true, Ordering::Release);
}

/// CPU ids as `0,1,2`: one token on the line, so the format check can split on
/// spaces.
struct CpuList<'a>(&'a [u32]);

impl core::fmt::Display for CpuList<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        for (i, cpu) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(",")?;
            }
            write!(f, "{cpu}")?;
        }
        Ok(())
    }
}

/// Bytes per second as hundredths of GB/s, from `bytes` over `cycles`.
fn centi_gbps(bytes: u64, cycles: u64, hz: u64) -> u64 {
    if cycles == 0 || hz == 0 {
        return 0;
    }
    (u128::from(bytes) * u128::from(hz) * 100 / u128::from(cycles) / 1_000_000_000) as u64
}

/// One CPU of each hybrid identity present (so E and LP-E cores each get one):
/// `(identity, cpu)`.
fn one_per_type(types: &[u32]) -> Vec<(u32, usize)> {
    let mut out: Vec<(u32, usize)> = Vec::new();
    for (cpu, t) in types.iter().enumerate() {
        if !out.iter().any(|(seen, _)| seen == t) {
            out.push((*t, cpu));
        }
    }
    out
}

/// Report one job: span from the earliest start to the latest end over the
/// active units, the CPUs they ran on, and how many ran elsewhere.
fn report(units: &Units, n: usize, mask: u64) -> (u64, Vec<u32>, usize) {
    let (mut first, mut last) = (u64::MAX, 0u64);
    let mut cpus = Vec::new();
    let mut moved = 0;
    for u in 0..n {
        if mask & (1 << u) == 0 {
            continue;
        }
        let (s, e, cpu, _) = units.get(u);
        first = first.min(s);
        last = last.max(e);
        cpus.push(cpu);
        if cpu as usize != u {
            moved += 1;
        }
    }
    (last.saturating_sub(first), cpus, moved)
}

fn bandwidth(online: usize, types: &[u32], hz: u64) {
    // The buffer: BW_BLOCKS direct-mapped blocks, filled so the reads touch RAM.
    let mut frames = Vec::new();
    if frames.try_reserve_exact(BW_BLOCKS).is_err() {
        count(&ERRORS);
        serial_println!("perf_probe bw error=nomem");
        return;
    }
    for _ in 0..BW_BLOCKS {
        match crate::mm::with_frame_alloc(|fa| fa.allocate_blocks(BW_BLOCK_ORDER)) {
            Some(frame) => frames.push(frame),
            None => break,
        }
    }
    if frames.is_empty() {
        count(&ERRORS);
        serial_println!("perf_probe bw error=nomem order={}", BW_BLOCK_ORDER);
        return;
    }
    let mut table: Vec<usize> = Vec::new();
    if table.try_reserve_exact(frames.len()).is_err() {
        release(&frames);
        count(&ERRORS);
        serial_println!("perf_probe bw error=nomem");
        return;
    }
    for frame in &frames {
        let ptr = crate::mm::phys_to_virt(frame.start_address()).as_mut_ptr::<u8>();
        // SAFETY: a freshly allocated, owned, direct-mapped block.
        unsafe { core::ptr::write_bytes(ptr, 0x5a, BW_BLOCK_BYTES) };
        table.push(ptr as usize);
    }
    let total = (table.len() * BW_BLOCK_BYTES) as u64;
    if table.len() < BW_BLOCKS {
        serial_println!(
            "perf_probe bw reduced blocks={} of={}",
            table.len(),
            BW_BLOCKS
        );
    }
    let kernel = ProbeKernel::StreamRead {
        table_ptr: table.as_ptr() as usize,
        blocks: table.len(),
        block_bytes: BW_BLOCK_BYTES,
    };

    // All cores, at each thread count: units 0..n, all active. Best of two
    // timed runs after a warm-up.
    for &want in &BW_THREADS {
        let n = want.min(online).min(table.len());
        let mask = u64::MAX >> (64 - n);
        let _ = Units::run(kernel, n, mask);
        let mut best: Option<(u64, Vec<u32>, usize)> = None;
        for _ in 0..2 {
            if let Some(units) = Units::run(kernel, n, mask) {
                let r = report(&units, n, mask);
                if best.as_ref().is_none_or(|b| r.0 < b.0) {
                    best = Some(r);
                }
            }
        }
        match best {
            Some((cycles, cpus, moved)) => {
                count(&BW_ROWS);
                serial_println!(
                    "perf_probe bw threads={} want={} centi_gbps={} bytes={} cycles={} cpus={} moved={}",
                    n,
                    want,
                    centi_gbps(total, cycles, hz),
                    total,
                    cycles,
                    CpuList(&cpus),
                    moved
                );
            }
            None => {
                count(&ERRORS);
                serial_println!("perf_probe bw threads={} error=run", n);
            }
        }
    }

    // One CPU of each type: only that unit active.
    for (t, cpu) in one_per_type(types) {
        let mask = 1u64 << cpu;
        let _ = Units::run(kernel, cpu + 1, mask);
        match Units::run(kernel, cpu + 1, mask) {
            Some(units) => {
                let (cycles, cpus, moved) = report(&units, cpu + 1, mask);
                count(&BW_ROWS);
                serial_println!(
                    "perf_probe bw type={} native={:#x} cpu={} centi_gbps={} cycles={} ran_on={} moved={}",
                    type_name(t),
                    native(t),
                    cpu,
                    centi_gbps(total, cycles, hz),
                    cycles,
                    CpuList(&cpus),
                    moved
                );
            }
            None => {
                count(&ERRORS);
                serial_println!("perf_probe bw type={} error=run", type_name(t));
            }
        }
    }
    release(&frames);
}

fn release(frames: &[x86_64::structures::paging::PhysFrame]) {
    for frame in frames {
        crate::mm::with_frame_alloc(|fa| fa.deallocate_blocks(*frame, BW_BLOCK_ORDER));
    }
}

fn vnni(types: &[u32], hz: u64) {
    let kernel = ProbeKernel::Vnni { iters: VNNI_ITERS };
    for (t, cpu) in one_per_type(types) {
        let mask = 1u64 << cpu;
        let Some(units) = Units::run(kernel, cpu + 1, mask) else {
            count(&ERRORS);
            serial_println!("perf_probe vnni type={} error=run", type_name(t));
            continue;
        };
        let (start, end, ran_on, _) = units.get(cpu);
        if start == 0 && end == 0 {
            // The unit ran nothing: AVX-VNNI can't run there. The reason and
            // bits shown are the BSP's (a hybrid part reports the same feature
            // bits on every core).
            let (reason, ecx1, eax71, xcr0) = vnni_state();
            count(&VNNI_ROWS);
            serial_println!(
                "perf_probe vnni type={} native={:#x} cpu={} vnni=absent bsp_reason={} bsp_leaf1_ecx={:#x} bsp_leaf7_1_eax={:#x} bsp_xcr0={:#x}",
                type_name(t),
                native(t),
                cpu,
                reason.unwrap_or("bsp_has_it"),
                ecx1,
                eax71,
                xcr0
            );
            continue;
        }
        let cycles = end.saturating_sub(start);
        // 8 chains x 32 byte multiply-adds per round, as millions per second.
        let macs = u128::from(VNNI_ITERS) * 8 * 32;
        let mops = if cycles == 0 || hz == 0 {
            0
        } else {
            (macs * u128::from(hz) / u128::from(cycles) / 1_000_000) as u64
        };
        count(&VNNI_ROWS);
        serial_println!(
            "perf_probe vnni type={} native={:#x} cpu={} mmacs={} cycles={} ran_on={} moved={}",
            type_name(t),
            native(t),
            cpu,
            mops,
            cycles,
            ran_on,
            usize::from(ran_on as usize != cpu)
        );
    }
}
