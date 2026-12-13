// SPDX-License-Identifier: MPL-2.0
//! OT-128 C0: the measurement probe for the Zenbook run
//! (`docs/NOTE-2026-12-07-ot128-c0-probe.md` is the design, revised for
//! relay 699).
//!
//! Default-off feature `arthur-perf-probe`; `main.rs` refuses it with
//! `product`. Once at boot it prints fixed-format `perf_probe` lines: each
//! CPU's identity, streaming-read bandwidth at 1/4/8/16 threads and on one CPU
//! of each identity, and the AVX-VNNI rate on one CPU of each identity.
//!
//! **Placement.** Every measurement goes through
//! [`super::par_matmul::run_probe_targeted`], which runs unit `i` on the CPU
//! the probe names and returns `Busy` instead of running inline. A unit records
//! the CPU it started and ended on; a steal shows as `ran_on` differing from
//! the target, and as the run's `steals=` count.
//!
//! **Partition boundary.** A partition ([`run_unit`], [`identity`]) only reads
//! CPUID/XCR0/TSC, reads the buffer or runs registers, and returns words. The
//! buffer, the result storage, every format and every print are here, before
//! publication or after the join.
//!
//! **Bounds.** Work is bounded by bytes and iteration counts, never by time:
//! one pass over at most [`BW_BLOCKS`] × 16 MiB per run, [`VNNI_ITERS`]
//! rounds per VNNI run, a fixed number of runs. The TSC only measures.

extern crate alloc;

use alloc::vec::Vec;
use core::arch::x86_64::{__cpuid, __cpuid_count};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use super::par_matmul::{PROBE_OUT_WORDS, ProbeError, ProbeKernel, run_probe_targeted};
use crate::serial_println;

/// Bandwidth buffer: up to this many blocks of `BW_BLOCK_ORDER` (16 MiB each,
/// 256 MiB in all: far beyond any last-level cache).
pub const BW_BLOCKS: usize = 16;
/// Fewer blocks than this (64 MiB) and the bandwidth runs are skipped: the
/// working set could sit in a large cache.
pub const BW_MIN_BLOCKS: usize = 4;
const BW_BLOCK_ORDER: usize = 12;
const BW_BLOCK_BYTES: usize = 4096 << BW_BLOCK_ORDER;
/// Thread counts for the all-core bandwidth runs (clamped to the online CPUs).
const BW_THREADS: [usize; 4] = [1, 4, 8, 16];
/// `vpdpbusd` rounds per VNNI run (8 independent chains each).
pub const VNNI_ITERS: u64 = 20_000_000;
/// The most CPUs the probe addresses.
pub const MAX_CPUS: usize = 64;

/// [`identity`]'s flags word.
pub const IDENT_LEAF_1A: u32 = 1 << 0;
pub const IDENT_L3: u32 = 1 << 1;
pub const IDENT_HYBRID: u32 = 1 << 2;

/// A unit's status word. Every refusal is decided on the executing CPU, in
/// this order, before any instruction it guards runs.
pub const STATUS_OK: u32 = 0;
pub const STATUS_NO_LEAF7: u32 = 1;
/// OSXSAVE or AVX clear: XCR0 is unreadable (XGETBV would fault).
pub const STATUS_NO_AVX: u32 = 2;
pub const STATUS_XCR0_NO_YMM: u32 = 3;
pub const STATUS_NO_AVX2: u32 = 4;
pub const STATUS_NO_LEAF7_1: u32 = 5;
pub const STATUS_NO_AVX_VNNI: u32 = 6;

fn status_name(s: u32) -> &'static str {
    match s {
        STATUS_OK => "ok",
        STATUS_NO_LEAF7 => "no_leaf7",
        STATUS_NO_AVX => "no_avx_xcr0_unreadable",
        STATUS_XCR0_NO_YMM => "xcr0_no_ymm",
        STATUS_NO_AVX2 => "no_avx2",
        STATUS_NO_LEAF7_1 => "no_leaf7_1",
        STATUS_NO_AVX_VNNI => "no_avx_vnni",
        _ => "unknown",
    }
}

static DONE: AtomicBool = AtomicBool::new(false);
/// How many CPUs the start snapshot admitted, and which ([`ADMITTED`]).
static ONLINE: AtomicUsize = AtomicUsize::new(0);
/// The start snapshot's CPU ids, in ascending order; the first [`ONLINE`]
/// entries are meaningful. Written once, before `DONE`'s `Release`.
static ADMITTED: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(0) }; MAX_CPUS];
static IDENTIFIED: AtomicUsize = AtomicUsize::new(0);
static IDS: AtomicUsize = AtomicUsize::new(0);
static BW_ROWS: AtomicUsize = AtomicUsize::new(0);
static VNNI_ROWS: AtomicUsize = AtomicUsize::new(0);
static ERRORS: AtomicUsize = AtomicUsize::new(0);

/// What the boot probe covered, for the QEMU scenario.
pub struct Summary {
    pub done: bool,
    /// The CPUs admitted at the probe's start (relay 749 1b): a snapshot, not
    /// a final census. `admitted[..online]`, ascending.
    pub online: usize,
    pub admitted: [u32; MAX_CPUS],
    /// CPUs whose identity unit ran on that CPU.
    pub identified: usize,
    /// Distinct identities among them.
    pub ids: usize,
    /// `bw` result rows (thread counts, then one per identity).
    pub bw_rows: usize,
    /// `vnni` result rows.
    pub vnni_rows: usize,
    /// `error=` and `skip` rows.
    pub errors: usize,
}

pub fn summary() -> Summary {
    Summary {
        done: DONE.load(Ordering::Acquire),
        online: ONLINE.load(Ordering::Relaxed),
        admitted: core::array::from_fn(|i| ADMITTED[i].load(Ordering::Relaxed)),
        identified: IDENTIFIED.load(Ordering::Relaxed),
        ids: IDS.load(Ordering::Relaxed),
        bw_rows: BW_ROWS.load(Ordering::Relaxed),
        vnni_rows: VNNI_ROWS.load(Ordering::Relaxed),
        errors: ERRORS.load(Ordering::Relaxed),
    }
}

fn count(c: &AtomicUsize) {
    c.fetch_add(1, Ordering::Relaxed);
}

// ---- inside a partition: CPUID, XCR0, TSC and the kernels only ----

/// This CPU's identity: CPUID leaf `0x1A` EAX (core type in 31:24, native model
/// ID in 23:0; 0 when the leaf isn't there) and the flags [`IDENT_LEAF_1A`],
/// [`IDENT_L3`] (leaf 4 lists a level-3 cache for this core) and
/// [`IDENT_HYBRID`] (leaf 7 EDX bit 15). Checks the highest basic leaf before
/// each leaf it reads.
pub fn identity() -> (u32, u32) {
    let max = __cpuid(0).eax;
    let mut flags = 0;
    let mut leaf1a = 0;
    if max >= 0x1A {
        leaf1a = __cpuid_count(0x1A, 0).eax;
        if leaf1a != 0 {
            flags |= IDENT_LEAF_1A;
        }
    }
    if max >= 4 {
        // Leaf 4 subleaves end at cache type 0; bounded at 16.
        for sub in 0..16 {
            let eax = __cpuid_count(4, sub).eax;
            if eax & 0x1F == 0 {
                break;
            }
            if (eax >> 5) & 0x7 == 3 {
                flags |= IDENT_L3;
            }
        }
    }
    if max >= 7 && __cpuid_count(7, 0).edx & (1 << 15) != 0 {
        flags |= IDENT_HYBRID;
    }
    (leaf1a, flags)
}

/// A timing boundary (relay 732 5b): `MFENCE; LFENCE; RDTSC; LFENCE`.
///
/// Intel SDM vol. 2B, RDTSC: RDTSC isn't serializing. `MFENCE; LFENCE`
/// before it make it wait until every earlier instruction has completed and
/// every earlier load and store is globally visible, so an end stamp can't
/// be read while the measured loads are still outstanding. `LFENCE` after it
/// keeps later instructions from starting before the stamp, so a start stamp
/// can't be overtaken by the measured work. The same pair serves both ends.
/// The `asm!` block has no `nomem`/`pure`, so the compiler can't move
/// memory accesses across it either; the VNNI loop is a separate
/// `target_feature` function, called between the two stamps.
#[inline]
fn tsc() -> u64 {
    let lo: u32;
    let hi: u32;
    // SAFETY: fences and RDTSC only; reads the TSC into EDX:EAX, no stack.
    unsafe {
        core::arch::asm!(
            "mfence",
            "lfence",
            "rdtsc",
            "lfence",
            out("eax") lo,
            out("edx") hi,
            options(nostack, preserves_flags)
        );
    }
    ((hi as u64) << 32) | lo as u64
}

/// The AVX-VNNI guard sequence on this CPU (relay 699 item 3; the order of
/// `ops::qk_matmul`'s checks): leaf 7 present; OSXSAVE and AVX before XGETBV;
/// XCR0 XMM and YMM; AVX2 (the loop's helpers); leaf 7 subleaf 1 present;
/// CPUID.(7,1):EAX[4].
pub fn vnni_status() -> u32 {
    const OSXSAVE: u32 = 1 << 27;
    const AVX: u32 = 1 << 28;
    if __cpuid(0).eax < 7 {
        return STATUS_NO_LEAF7;
    }
    let ecx1 = __cpuid(1).ecx;
    if ecx1 & (OSXSAVE | AVX) != OSXSAVE | AVX {
        return STATUS_NO_AVX;
    }
    // SAFETY: CPUID reported OSXSAVE on this CPU, so XGETBV(0) is valid.
    let xcr0 = unsafe { core::arch::x86_64::_xgetbv(0) };
    if xcr0 & 0b110 != 0b110 {
        return STATUS_XCR0_NO_YMM;
    }
    let leaf7 = __cpuid_count(7, 0);
    if leaf7.ebx & (1 << 5) == 0 {
        return STATUS_NO_AVX2;
    }
    if leaf7.eax < 1 {
        return STATUS_NO_LEAF7_1;
    }
    if __cpuid_count(7, 1).eax & (1 << 4) == 0 {
        return STATUS_NO_AVX_VNNI;
    }
    STATUS_OK
}

/// Run unit `rank` of `units` of `kernel` on this CPU: `(status, start, end)`
/// TSC stamps (0, 0 when nothing was timed). No allocation, no lock, no print.
pub(super) fn run_unit(kernel: ProbeKernel, rank: usize, units: usize) -> (u32, u64, u64) {
    match kernel {
        ProbeKernel::Identify => (STATUS_OK, 0, 0),
        ProbeKernel::StreamRead {
            table_ptr,
            blocks,
            block_bytes,
        } => {
            if units == 0 {
                return (STATUS_OK, 0, 0);
            }
            // SAFETY: `table_ptr` is the caller's live table of `blocks`
            // direct-mapped block addresses, held until after the join.
            let table = unsafe { core::slice::from_raw_parts(table_ptr as *const usize, blocks) };
            let start = tsc();
            let mut sum = 0u64;
            let mut b = rank;
            while b < blocks {
                // SAFETY: each block is `block_bytes` of mapped, owned memory.
                let words =
                    unsafe { core::slice::from_raw_parts(table[b] as *const u64, block_bytes / 8) };
                sum = sum.wrapping_add(read_sum(words));
                b += units;
            }
            let end = tsc();
            core::hint::black_box(sum);
            (STATUS_OK, start, end)
        }
        ProbeKernel::Vnni { iters } => {
            let status = vnni_status();
            if status != STATUS_OK {
                return (status, 0, 0);
            }
            let start = tsc();
            // SAFETY: `vnni_status` checked, on this CPU, AVX, OSXSAVE, XCR0
            // XMM+YMM, AVX2 and AVX-VNNI. Timer preemption is off for the unit
            // (the executor's guard), and the kernel saves YMM state on a
            // switch (`xsave-fpu`, which the feature implies).
            let acc = unsafe { vnni_loop(iters) };
            let end = tsc();
            core::hint::black_box(acc);
            (STATUS_OK, start, end)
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

/// `iters` rounds of eight independent VEX `vpdpbusd` chains (AVX-VNNI, not
/// the EVEX AVX-512 form): 8 × 32 byte multiply-adds per round.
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

// ---- outside partitions: storage, submission, formatting, printing ----

/// One unit's result, decoded from its words.
#[derive(Clone, Copy)]
struct Unit {
    start: u64,
    end: u64,
    cpu_start: u32,
    cpu_end: u32,
    leaf1a: u32,
    ident: u32,
    status: u32,
}

/// A submitted run's results and its steal count.
struct Run {
    units: Vec<Unit>,
    steals: u32,
}

/// The run id, on every line of a run (begin, result, error).
static RUN_ID: AtomicUsize = AtomicUsize::new(0);

/// CPU ids as `0,1,2`: one token, so the format check can split on spaces.
struct CpuList<'a>(&'a [u32]);

/// [`CpuList`] for the scenario's own lines.
#[cfg(feature = "neo-test-perf-probe")]
pub fn cpu_list(cpus: &[u32]) -> impl core::fmt::Display + '_ {
    CpuList(cpus)
}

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

/// An integer, or `na` when there's no TSC rate to compute it from.
struct OrNa(Option<u64>);

impl core::fmt::Display for OrNa {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(v) => write!(f, "{v}"),
            None => f.write_str("na"),
        }
    }
}

/// Submit one run: print its `begin` line (before publication), allocate the
/// result storage, run, decode. `None` after printing and counting the error.
fn submit(kernel: ProbeKernel, name: &str, targets: &[u32], size: u64) -> Option<(usize, Run)> {
    let id = RUN_ID.fetch_add(1, Ordering::Relaxed);
    serial_println!(
        "perf_probe run={} begin kernel={} targets={} size={}",
        id,
        name,
        CpuList(targets),
        size
    );
    let mut words: Vec<f32> = Vec::new();
    if words
        .try_reserve_exact(targets.len() * PROBE_OUT_WORDS)
        .is_err()
    {
        count(&ERRORS);
        serial_println!("perf_probe run={} error=nomem", id);
        return None;
    }
    words.resize(targets.len() * PROBE_OUT_WORDS, 0.0);
    let steals = match run_probe_targeted(kernel, targets, &mut words) {
        Ok(r) => r.steals,
        Err(e) => {
            count(&ERRORS);
            let why = match e {
                ProbeError::Busy => "busy",
                ProbeError::Targets => "targets",
            };
            serial_println!("perf_probe run={} error={}", id, why);
            return None;
        }
    };
    let mut units = Vec::new();
    if units.try_reserve_exact(targets.len()).is_err() {
        count(&ERRORS);
        serial_println!("perf_probe run={} error=nomem", id);
        return None;
    }
    for w in words.chunks_exact(PROBE_OUT_WORDS) {
        let b = |i: usize| w[i].to_bits();
        units.push(Unit {
            start: u64::from(b(0)) | (u64::from(b(1)) << 32),
            end: u64::from(b(2)) | (u64::from(b(3)) << 32),
            cpu_start: b(4),
            cpu_end: b(5),
            leaf1a: b(6),
            ident: b(7),
            status: b(8),
        });
    }
    Some((id, Run { units, steals }))
}

/// Units that didn't start and end on their target CPU.
fn moved(run: &Run, targets: &[u32]) -> usize {
    run.units
        .iter()
        .zip(targets)
        .filter(|(u, t)| u.cpu_start != **t || u.cpu_end != **t)
        .count()
}

fn type_name(leaf1a: u32) -> &'static str {
    match leaf1a >> 24 {
        0 => "?",
        0x40 => "P",
        0x20 => "E",
        _ => "other",
    }
}

/// The probe, once, at boot (after the APs poll and the TSC is calibrated).
pub fn run_at_boot() {
    let reported = crate::arch::x86_64::smp::online_cpu_count().clamp(1, MAX_CPUS);
    // The admitted CPUs (relay 732 1b, relay 749 1b): one pass over the
    // reported ids, taken once here and recorded. This CPU, and every CPU whose
    // `tlb_shootdown_ready` bit reads true now: it finished scheduler init and
    // is about to enter its poll loop. A CPU bring-up rejected never sets the
    // bit. The set is a snapshot, not a census: an AP that counted itself
    // ready but hasn't stored its bit yet (the degraded bring-up timeout
    // doesn't wait for every AP) is left out, and shootdown quiesce can
    // withdraw a bit for a while. Every later pass, and the scenario, uses this
    // recorded set rather than reading the bits again. No waiting.
    let me = crate::arch::x86_64::per_cpu::current_cpu_id();
    let mut all = [0u32; MAX_CPUS];
    let mut online = 0;
    for cpu in 0..reported as u32 {
        // Test only: leave CPU 1 out of the snapshot, as a late AP (bit
        // stored after this read) or a rejected one would be. The scenario
        // must then pass on the recorded set alone (relay 749 1b).
        #[cfg(feature = "neo-test-perf-probe-sparse")]
        if cpu == 1 && cpu != me {
            continue;
        }
        if cpu == me || crate::arch::x86_64::per_cpu::tlb_shootdown_ready(cpu) {
            all[online] = cpu;
            online += 1;
        }
    }
    let hz = crate::ai::forward_perf::tsc_hz();
    let invariant =
        __cpuid(0x8000_0000).eax >= 0x8000_0007 && __cpuid(0x8000_0007).edx & (1 << 8) != 0;
    // Rates only from an invariant, calibrated TSC (relay 732 5a). A
    // non-invariant TSC may change rate after calibration, so its cycles are
    // printed raw and every rate is `na`.
    let rate_hz = if invariant { hz } else { 0 };
    for (slot, &cpu) in ADMITTED.iter().zip(&all[..online]) {
        slot.store(cpu, Ordering::Relaxed);
    }
    ONLINE.store(online, Ordering::Relaxed);
    serial_println!(
        "perf_probe start reported={} admitted_at_start={} admitted_cpus={} tsc_hz={} tsc_invariant={} tsc_rate={}",
        reported,
        online,
        CpuList(&all[..online]),
        hz,
        u8::from(invariant),
        if hz == 0 {
            "none"
        } else if !invariant {
            "not_invariant"
        } else {
            "pit_calibrated"
        }
    );
    let hz = rate_hz;

    // Identify: each admitted CPU's identity, read on that CPU.
    let targets = &all[..online];
    let Some((id, run)) = submit(ProbeKernel::Identify, "identify", targets, 0) else {
        serial_println!("perf_probe done errors={}", ERRORS.load(Ordering::Relaxed));
        DONE.store(true, Ordering::Release);
        return;
    };
    // (CPUID 0x1A EAX, flags) per CPU; None when its unit ran elsewhere, so a
    // stolen unit never lends the stealing CPU's identity to another CPU.
    let mut ids: [Option<(u32, u32)>; MAX_CPUS] = [None; MAX_CPUS];
    let mut identified = 0;
    for (pos, u) in run.units.iter().enumerate() {
        let cpu = targets[pos];
        let own = u.cpu_start == cpu && u.cpu_end == cpu;
        if own {
            identified += 1;
            ids[pos] = Some((u.leaf1a, u.ident));
        }
        serial_println!(
            "perf_probe run={} cpu={} type={} native={:#x} leaf1a={} l3={} hybrid={} ran_on={}",
            id,
            cpu,
            if own { type_name(u.leaf1a) } else { "?" },
            if own { u.leaf1a & 0x00FF_FFFF } else { 0 },
            u8::from(own && u.ident & IDENT_LEAF_1A != 0),
            u8::from(own && u.ident & IDENT_L3 != 0),
            u8::from(own && u.ident & IDENT_HYBRID != 0),
            u.cpu_start
        );
    }
    // One CPU per distinct identity (CPUID 0x1A EAX and the flags, L3 included)
    // among the CPUs that identified themselves. E and LP-E cores separate only
    // as far as these raw values differ; the probe names no class.
    let mut reps: Vec<(u32, u32, u32)> = Vec::new();
    if reps.try_reserve_exact(online).is_err() {
        count(&ERRORS);
        serial_println!("perf_probe run={} error=nomem", id);
        serial_println!("perf_probe done errors={}", ERRORS.load(Ordering::Relaxed));
        DONE.store(true, Ordering::Release);
        return;
    }
    for (pos, slot) in ids.iter().enumerate().take(online) {
        if let Some((leaf1a, ident)) = *slot
            && !reps.iter().any(|&(l, f, _)| l == leaf1a && f == ident)
        {
            reps.push((leaf1a, ident, targets[pos]));
        }
    }
    IDENTIFIED.store(identified, Ordering::Relaxed);
    IDS.store(reps.len(), Ordering::Relaxed);
    serial_println!(
        "perf_probe run={} cpus n={} identified={} ids={} steals={}",
        id,
        online,
        identified,
        reps.len(),
        run.steals
    );

    bandwidth(online, &all, &reps, hz);
    vnni(&reps, hz);
    serial_println!("perf_probe done errors={}", ERRORS.load(Ordering::Relaxed));
    DONE.store(true, Ordering::Release);
}

/// Hundredths of GB/s from `bytes` over `cycles`; `None` without a rate.
fn centi_gbps(bytes: u64, cycles: u64, hz: u64) -> Option<u64> {
    if cycles == 0 || hz == 0 {
        return None;
    }
    Some((u128::from(bytes) * u128::from(hz) * 100 / u128::from(cycles) / 1_000_000_000) as u64)
}

/// The span from the earliest start to the latest end over a run's units.
fn span(run: &Run) -> u64 {
    let first = run.units.iter().map(|u| u.start).min().unwrap_or(0);
    let last = run.units.iter().map(|u| u.end).max().unwrap_or(0);
    last.saturating_sub(first)
}

fn ran_on(run: &Run) -> Vec<u32> {
    run.units.iter().map(|u| u.cpu_start).collect()
}

fn bandwidth(online: usize, all: &[u32; MAX_CPUS], reps: &[(u32, u32, u32)], hz: u64) {
    // The buffer, before any publication: up to BW_BLOCKS blocks, filled so the
    // reads touch RAM; fewer than BW_MIN_BLOCKS and the bandwidth runs skip.
    let mut frames = Vec::new();
    let mut table: Vec<usize> = Vec::new();
    if frames.try_reserve_exact(BW_BLOCKS).is_err() || table.try_reserve_exact(BW_BLOCKS).is_err() {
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
    if frames.len() < BW_MIN_BLOCKS {
        release(&frames);
        count(&ERRORS);
        serial_println!(
            "perf_probe bw skip reason=nomem got_blocks={} min_blocks={} block_bytes={}",
            frames.len(),
            BW_MIN_BLOCKS,
            BW_BLOCK_BYTES
        );
        return;
    }
    for frame in &frames {
        let ptr = crate::mm::phys_to_virt(frame.start_address()).as_mut_ptr::<u8>();
        // SAFETY: a freshly allocated, owned, direct-mapped block.
        unsafe { core::ptr::write_bytes(ptr, 0x5a, BW_BLOCK_BYTES) };
        table.push(ptr as usize);
    }
    let bytes = (table.len() * BW_BLOCK_BYTES) as u64;
    serial_println!(
        "perf_probe bw buffer blocks={} of={} bytes={}",
        table.len(),
        BW_BLOCKS,
        bytes
    );
    let kernel = ProbeKernel::StreamRead {
        table_ptr: table.as_ptr() as usize,
        blocks: table.len(),
        block_bytes: BW_BLOCK_BYTES,
    };

    // All cores at each thread count: CPUs 0..n. A warm-up, then the better of
    // two timed runs; a moved unit or a steal is printed with the row.
    for &want in &BW_THREADS {
        let n = want.min(online).min(table.len());
        let targets = &all[..n];
        let _ = submit(kernel, "bw_warmup", targets, bytes);
        let mut best: Option<(usize, Run)> = None;
        for _ in 0..2 {
            if let Some((id, run)) = submit(kernel, "bw", targets, bytes)
                && best.as_ref().is_none_or(|(_, b)| span(&run) < span(b))
            {
                best = Some((id, run));
            }
        }
        if let Some((id, run)) = best {
            count(&BW_ROWS);
            let cycles = span(&run);
            serial_println!(
                "perf_probe run={} bw threads={} want={} bytes={} cycles={} centi_gbps={} ran_on={} moved={} steals={}",
                id,
                n,
                want,
                bytes,
                cycles,
                OrNa(centi_gbps(bytes, cycles, hz)),
                CpuList(&ran_on(&run)),
                moved(&run, targets),
                run.steals
            );
        }
    }

    // One CPU of each identity, alone.
    for &(leaf1a, _, cpu) in reps {
        let targets = [cpu];
        let _ = submit(kernel, "bw_warmup", &targets, bytes);
        if let Some((id, run)) = submit(kernel, "bw", &targets, bytes) {
            count(&BW_ROWS);
            let cycles = span(&run);
            serial_println!(
                "perf_probe run={} bw type={} native={:#x} cpu={} bytes={} cycles={} centi_gbps={} ran_on={} moved={} steals={}",
                id,
                type_name(leaf1a),
                leaf1a & 0x00FF_FFFF,
                cpu,
                bytes,
                cycles,
                OrNa(centi_gbps(bytes, cycles, hz)),
                CpuList(&ran_on(&run)),
                moved(&run, &targets),
                run.steals
            );
        }
    }
    // After the last join: nothing reads the buffer any more.
    release(&frames);
}

fn release(frames: &[x86_64::structures::paging::PhysFrame]) {
    for frame in frames {
        crate::mm::with_frame_alloc(|fa| fa.deallocate_blocks(*frame, BW_BLOCK_ORDER));
    }
}

fn vnni(reps: &[(u32, u32, u32)], hz: u64) {
    let kernel = ProbeKernel::Vnni { iters: VNNI_ITERS };
    for &(leaf1a, _, cpu) in reps {
        let targets = [cpu];
        let Some((id, run)) = submit(kernel, "vnni", &targets, VNNI_ITERS) else {
            continue;
        };
        let u = run.units[0];
        let cycles = u.end.saturating_sub(u.start);
        // 8 chains × 32 byte multiply-adds per round, as millions per second.
        let mmacs = (u.status == STATUS_OK && cycles != 0 && hz != 0).then(|| {
            (u128::from(VNNI_ITERS) * 8 * 32 * u128::from(hz) / u128::from(cycles) / 1_000_000)
                as u64
        });
        count(&VNNI_ROWS);
        serial_println!(
            "perf_probe run={} vnni type={} native={:#x} cpu={} status={} iters={} cycles={} mmacs={} ran_on={} moved={} steals={}",
            id,
            type_name(leaf1a),
            leaf1a & 0x00FF_FFFF,
            cpu,
            status_name(u.status),
            VNNI_ITERS,
            cycles,
            OrNa(mmacs),
            u.cpu_start,
            moved(&run, &targets),
            run.steals
        );
    }
}
