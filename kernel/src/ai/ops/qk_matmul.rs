// SPDX-License-Identifier: MPL-2.0
//! Scalar/native quant dot products and q8 activation quantization helpers.
//!
//! Raw-source basis: ggml-org/llama.cpp
//! `74ade52741203e5c8f81eaf06a96cb1cfe15f2a3`, `ggml/src/ggml-common.h`
//! (`block_q4_K`/`block_q5_0`/`block_q5_K`/`block_q6_K`/`block_q8_0`/`block_q8_K`),
//! `ggml/src/ggml-quants.c` (`quantize_row_q8_0_ref`,
//! `quantize_row_q8_K_ref`), and `ggml/src/ggml-cpu/quants.c`
//! (`ggml_vec_dot_q*_q8_*_generic`).
use super::q4_k::{self, Q4_K_BLOCK_BYTES, Q4_K_SCALE_BYTES, Q4_K_VALUES};

pub const Q5_0_VALUES: usize = 32;
pub const Q5_0_BLOCK_BYTES: usize = 22;
pub const Q5_K_VALUES: usize = Q4_K_VALUES;
pub const Q5_K_BLOCK_BYTES: usize = 176;
pub const Q6_K_VALUES: usize = Q4_K_VALUES;
pub const Q6_K_BLOCK_BYTES: usize = 210;
pub const Q8_0_VALUES: usize = 32;
pub const Q8_0_BLOCK_BYTES: usize = 34;
pub const Q8_K_VALUES: usize = Q4_K_VALUES;
pub const Q8_K_BSUMS: usize = Q8_K_VALUES / 16;
pub const Q8_K_BLOCK_BYTES: usize = 4 + Q8_K_VALUES + Q8_K_BSUMS * 2;

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum QKMatmulError {
    Length,
    Shape,
    Q4KScale,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BlockQ8K {
    pub d: f32,
    pub qs: [i8; Q8_K_VALUES],
    pub bsums: [i16; Q8_K_BSUMS],
}

impl BlockQ8K {
    pub const ZERO: Self = Self {
        d: 0.0,
        qs: [0; Q8_K_VALUES],
        bsums: [0; Q8_K_BSUMS],
    };

    pub fn write_bytes(&self, out: &mut [u8]) -> Result<(), QKMatmulError> {
        if out.len() != Q8_K_BLOCK_BYTES {
            return Err(QKMatmulError::Length);
        }
        out[0..4].copy_from_slice(&self.d.to_le_bytes());
        let mut idx = 0usize;
        while idx < Q8_K_VALUES {
            out[4 + idx] = self.qs[idx] as u8;
            idx += 1;
        }
        let mut bsum_idx = 0usize;
        while bsum_idx < Q8_K_BSUMS {
            let off = 4 + Q8_K_VALUES + bsum_idx * 2;
            out[off..off + 2].copy_from_slice(&self.bsums[bsum_idx].to_le_bytes());
            bsum_idx += 1;
        }
        Ok(())
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BlockQ8Zero {
    pub d: f32,
    pub qs: [i8; Q8_0_VALUES],
}

impl BlockQ8Zero {
    pub const ZERO: Self = Self {
        d: 0.0,
        qs: [0; Q8_0_VALUES],
    };

    pub fn write_bytes(&self, out: &mut [u8]) -> Result<(), QKMatmulError> {
        if out.len() != Q8_0_BLOCK_BYTES {
            return Err(QKMatmulError::Length);
        }
        out[0..2].copy_from_slice(&f32_to_f16_bits(self.d).to_le_bytes());
        let mut idx = 0usize;
        while idx < Q8_0_VALUES {
            out[2 + idx] = self.qs[idx] as u8;
            idx += 1;
        }
        Ok(())
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum QKMatmulKernel {
    Scalar,
    /// Select the AVX2 dot when the default-off `phase9-avx2-matmul` code is
    /// compiled and runtime CPUID/XCR0 proves it is safe; otherwise use scalar.
    AutoAvx2,
}

pub fn quantize_row_q8_k(input: &[f32], out: &mut [BlockQ8K]) -> Result<(), QKMatmulError> {
    if !input.len().is_multiple_of(Q8_K_VALUES) || out.len() != input.len() / Q8_K_VALUES {
        return Err(QKMatmulError::Length);
    }

    let mut block_idx = 0usize;
    while block_idx < out.len() {
        let base = block_idx * Q8_K_VALUES;
        quantize_block_q8_k(&input[base..base + Q8_K_VALUES], &mut out[block_idx])?;
        block_idx += 1;
    }
    Ok(())
}

/// Same shape contract as `quantize_row_q8_k`, with an explicit kernel
/// selector. The default entry point above deliberately remains scalar so
/// Phase 9.2's in-kernel forward path cannot start using YMM state by
/// accident — mirrors the 9.3 matmul dispatch.
pub fn quantize_row_q8_k_with_kernel(
    input: &[f32],
    out: &mut [BlockQ8K],
    kernel: QKMatmulKernel,
) -> Result<(), QKMatmulError> {
    if !input.len().is_multiple_of(Q8_K_VALUES) || out.len() != input.len() / Q8_K_VALUES {
        return Err(QKMatmulError::Length);
    }

    #[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-avx2-matmul")))]
    {
        if kernel == QKMatmulKernel::AutoAvx2 && avx2::runtime_available() {
            let mut block_idx = 0usize;
            while block_idx < out.len() {
                let base = block_idx * Q8_K_VALUES;
                // SAFETY: `runtime_available` checked CPUID AVX/AVX2, OSXSAVE,
                // and XCR0 XMM/YMM state enablement immediately before this
                // target-feature call. Block length is validated above.
                unsafe {
                    avx2::quantize_block_q8_k(
                        &input[base..base + Q8_K_VALUES],
                        &mut out[block_idx],
                    )?
                };
                block_idx += 1;
            }
            return Ok(());
        }
    }

    let _ = kernel;
    quantize_row_q8_k(input, out)
}

pub fn quantize_row_q8_0(input: &[f32], out: &mut [BlockQ8Zero]) -> Result<(), QKMatmulError> {
    if !input.len().is_multiple_of(Q8_0_VALUES) || out.len() != input.len() / Q8_0_VALUES {
        return Err(QKMatmulError::Length);
    }

    let mut block_idx = 0usize;
    while block_idx < out.len() {
        let base = block_idx * Q8_0_VALUES;
        quantize_block_q8_0(&input[base..base + Q8_0_VALUES], &mut out[block_idx])?;
        block_idx += 1;
    }
    Ok(())
}

pub fn quantize_row_q8_0_with_kernel(
    input: &[f32],
    out: &mut [BlockQ8Zero],
    kernel: QKMatmulKernel,
) -> Result<(), QKMatmulError> {
    let _ = kernel;
    quantize_row_q8_0(input, out)
}

pub fn write_q8_0_blocks(blocks: &[BlockQ8Zero], out: &mut [u8]) -> Result<(), QKMatmulError> {
    if out.len() != blocks.len() * Q8_0_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }
    let mut idx = 0usize;
    while idx < blocks.len() {
        let off = idx * Q8_0_BLOCK_BYTES;
        blocks[idx].write_bytes(&mut out[off..off + Q8_0_BLOCK_BYTES])?;
        idx += 1;
    }
    Ok(())
}

pub fn write_q8_k_blocks(blocks: &[BlockQ8K], out: &mut [u8]) -> Result<(), QKMatmulError> {
    if out.len() != blocks.len() * Q8_K_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }
    let mut idx = 0usize;
    while idx < blocks.len() {
        let off = idx * Q8_K_BLOCK_BYTES;
        blocks[idx].write_bytes(&mut out[off..off + Q8_K_BLOCK_BYTES])?;
        idx += 1;
    }
    Ok(())
}

/// The AVX2 decision, decided once instead of per dot product (Arthur
/// latency NOTE, fix 2). Every dot product used to run CPUID + XGETBV to
/// decide, about 450k serializing instructions per token (each a VM exit under
/// a hypervisor).
///
/// **The decision must hold on the CPU that executes**, and any CPU may run a
/// matmul (a `par_matmul` partition, or a generation on a migrated thread).
/// XCR0 is per-CPU and CPUs need not agree (an AP without XSAVE never writes
/// XCR0; an FXSAVE build leaves firmware's XCR0 per CPU). So it is a census:
///
/// 1. every CPU reports its own local check ([`report_cpu_avx2`]) in its own
///    `enable_sse`, after its XCR0 setup and before it can poll for or run a
///    matmul;
/// 2. any "no" vetoes at once: the decision becomes "no", which is safe on
///    every CPU (scalar runs everywhere);
/// 3. "yes" is published ([`publish_avx2_decision`]) only when every online CPU
///    has reported and none vetoed; a CPU that reports later still vetoes,
///    on itself, before it runs any matmul;
/// 4. until a decision exists, the hot path runs the old local check.
///
/// The state is one atomic word changed only by read-modify-write, so a veto
/// and a publish cannot interleave into a stale "yes".
pub static AVX2_CENSUS: Avx2Census = Avx2Census::new();

/// OT-128 C1: the AVX-VNNI decision, the same census as AVX2 (every online CPU
/// reports its own CPUID + XCR0 check; any "no" vetoes; "yes" only when all have
/// reported). Hybrid parts must agree on every core before the tiled kernel runs.
pub static VNNI_CENSUS: Avx2Census = Avx2Census::new();

/// OT-128 C1 runtime state: an operator switch plus the latched boot
/// self-check. The tiled kernel runs only when the switch is on AND the
/// self-check has passed; it starts unchecked (so unavailable), and a failed
/// check is permanent: turning the switch back on cannot revive it (relay 567,
/// item 5). The compile-time kill-switch is the `phase9-vnni-matmul` feature:
/// off, none of the C1 code is compiled.
///
/// Private to this module (relay 584): only [`q8_0_vnni_self_check`] records a
/// result, so no other code can mark the kernel checked. The public operator
/// API is [`set_q8_0_vnni_enabled`]; `c1_switch_stays_private` guards this.
#[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul")))]
struct VnniSwitch {
    enable: core::sync::atomic::AtomicBool,
    state: core::sync::atomic::AtomicU8,
}

#[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul")))]
const VNNI_UNCHECKED: u8 = 0;
#[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul")))]
const VNNI_PASSED: u8 = 1;
#[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul")))]
const VNNI_FAILED: u8 = 2;

#[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul")))]
impl VnniSwitch {
    const fn new() -> Self {
        Self {
            enable: core::sync::atomic::AtomicBool::new(true),
            state: core::sync::atomic::AtomicU8::new(VNNI_UNCHECKED),
        }
    }

    /// The operator switch. `false` forces the pre-C1 path, bit for bit.
    /// `true` re-enables only a kernel whose self-check passed.
    fn set_enabled(&self, on: bool) {
        self.enable.store(on, core::sync::atomic::Ordering::Release);
    }

    /// Switch on and self-check passed.
    fn usable(&self) -> bool {
        self.enable.load(core::sync::atomic::Ordering::Acquire)
            && self.state.load(core::sync::atomic::Ordering::Acquire) == VNNI_PASSED
    }

    fn failed(&self) -> bool {
        self.state.load(core::sync::atomic::Ordering::Acquire) == VNNI_FAILED
    }

    /// Record a self-check result. A failure latches over anything; a pass
    /// only moves "unchecked" to "passed", never "failed" to "passed".
    /// Returns whether the kernel is now checked and passed.
    fn record_check(&self, passed: bool) -> bool {
        use core::sync::atomic::Ordering;
        if passed {
            let _ = self.state.compare_exchange(
                VNNI_UNCHECKED,
                VNNI_PASSED,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        } else {
            self.state.store(VNNI_FAILED, Ordering::Release);
        }
        self.state.load(Ordering::Acquire) == VNNI_PASSED
    }
}

/// The C1 switch the dispatch reads (private; see [`VnniSwitch`]).
#[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul")))]
static Q8_0_VNNI_SWITCH: VnniSwitch = VnniSwitch::new();

/// Turn the C1 tiled kernel on or off at runtime. Turning it on has no effect
/// unless the boot self-check passed; a failed check stays failed.
#[allow(dead_code)]
pub fn set_q8_0_vnni_enabled(on: bool) {
    #[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul")))]
    Q8_0_VNNI_SWITCH.set_enabled(on);
    #[cfg(not(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul"))))]
    let _ = on;
}

/// Whether both censuses have PUBLISHED "yes": every online CPU reported AVX2
/// and AVX-VNNI. An undecided census is "no" here, never this CPU's own check,
/// so the kernel cannot run before every CPU has reported (relay 567, item 1).
pub fn vnni_censuses_agree(avx2: &Avx2Census, vnni: &Avx2Census) -> bool {
    avx2.decision() == Avx2Decision::Yes && vnni.decision() == Avx2Decision::Yes
}

/// This CPU's own AVX-VNNI check (CPUID.(7,1):EAX[4], plus the AVX2/XCR0 check).
/// "No" when the C1 kernel is not compiled.
pub fn local_vnni_check() -> bool {
    #[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul")))]
    {
        vnni::runtime_available_uncached()
    }
    #[cfg(not(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul"))))]
    {
        false
    }
}

/// Report the calling CPU's AVX-VNNI check to its census.
pub fn report_cpu_vnni() -> bool {
    let yes = local_vnni_check();
    VNNI_CENSUS.report(yes);
    yes
}

/// Publish the AVX-VNNI census (same rule as [`publish_avx2_decision`]).
pub fn publish_vnni_decision(online_cpus: u32) -> Avx2Decision {
    VNNI_CENSUS.publish(online_cpus)
}

/// Host tools' single-CPU shortcut, as [`init_avx2_decision`].
#[allow(dead_code)]
pub fn init_vnni_decision() -> bool {
    report_cpu_vnni();
    VNNI_CENSUS.publish(VNNI_CENSUS.reported()) == Avx2Decision::Yes
}

/// Whether the C1 tiled kernel would run now: compiled, both censuses
/// published "yes", the boot self-check passed, and the switch on.
#[allow(dead_code)]
pub fn q8_0_vnni_active() -> bool {
    #[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul")))]
    {
        vnni_censuses_agree(&AVX2_CENSUS, &VNNI_CENSUS) && Q8_0_VNNI_SWITCH.usable()
    }
    #[cfg(not(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul"))))]
    {
        false
    }
}

/// OT-128 C1 boot self-check: on a fixed set of hand-built blocks (weights
/// spanning -128..=127, scales including f16 subnormals, zero, the largest
/// normal), the tiled kernel must equal the per-column path bit for bit. It
/// calls the tiled kernel directly (dispatch never runs an unchecked kernel),
/// and records the result in [`Q8_0_VNNI_SWITCH`]: a pass makes the kernel
/// usable, a mismatch disables it for good. Returns `true` when the censuses
/// have not both published "yes" (nothing to check; the kernel stays off), or
/// when the check passed (now or earlier); `false` after a failure.
#[allow(dead_code)]
pub fn q8_0_vnni_self_check() -> bool {
    #[cfg(not(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul"))))]
    {
        true
    }
    #[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul")))]
    {
        if !vnni_censuses_agree(&AVX2_CENSUS, &VNNI_CENSUS) {
            return true;
        }
        if Q8_0_VNNI_SWITCH.failed() {
            return false;
        }
        Q8_0_VNNI_SWITCH.record_check(q8_0_vnni_tiled_matches_per_column())
    }
}

/// The self-check's comparison: the tiled kernel (called directly) against
/// the per-column path on the fixed blocks. Only called once both censuses
/// published "yes".
#[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul")))]
fn q8_0_vnni_tiled_matches_per_column() -> bool {
    const BLOCKS: usize = 3;
    const COLS: usize = 7; // one 4-column tile plus a 3-column remainder
    const ROWS: usize = 2;
    let scales: [u16; 6] = [0x3c00, 0x0001, 0x03ff, 0x7bff, 0x0000, 0xb555];
    let mut rhs = [0u8; COLS * BLOCKS * Q8_0_BLOCK_BYTES];
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut idx = 0usize;
    while idx < COLS * BLOCKS {
        let off = idx * Q8_0_BLOCK_BYTES;
        let scale = scales[idx % scales.len()].to_le_bytes();
        rhs[off] = scale[0];
        rhs[off + 1] = scale[1];
        let mut lane = 0usize;
        while lane < Q8_0_VALUES {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            rhs[off + 2 + lane] = if (idx + lane).is_multiple_of(11) {
                0x80
            } else {
                seed as u8
            };
            lane += 1;
        }
        idx += 1;
    }
    let mut lhs = [BlockQ8Zero::ZERO; ROWS * BLOCKS];
    let mut b = 0usize;
    while b < ROWS * BLOCKS {
        lhs[b].d = [0.25f32, 1.0e-3, 7.5][b % 3];
        let mut lane = 0usize;
        while lane < Q8_0_VALUES {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            lhs[b].qs[lane] = if lane == 5 {
                -127
            } else {
                ((seed as u8) % 255) as i8
            };
            lane += 1;
        }
        b += 1;
    }
    let mut tiled = [0f32; ROWS * COLS];
    let mut reference = [0f32; ROWS * COLS];
    // SAFETY: only called after both censuses published "yes": every online
    // CPU has AVX2, AVX-VNNI and XCR0 YMM state. Lengths: lhs = ROWS * BLOCKS
    // blocks, rhs = COLS * BLOCKS blocks of 34 bytes, out = ROWS * COLS.
    unsafe { vnni::matmul_q8_0_q8_0(&lhs, &rhs, ROWS, COLS, BLOCKS, &mut tiled) };
    let ok_ref = matmul_q8_0_q8_0_per_column(
        &lhs,
        &rhs,
        ROWS,
        COLS,
        BLOCKS,
        &mut reference,
        QKMatmulKernel::AutoAvx2,
    )
    .is_ok();
    ok_ref
        && tiled
            .iter()
            .zip(reference.iter())
            .all(|(a, b)| a.to_bits() == b.to_bits())
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Avx2Decision {
    /// Not decided yet: the caller runs its own local check.
    Undecided,
    No,
    Yes,
}

pub struct Avx2Census {
    /// bits 1..0: decision (0 undecided, 1 no, 2 yes); bit 2: veto;
    /// bits 63..32: CPUs that have reported.
    word: core::sync::atomic::AtomicU64,
}

const CENSUS_DECISION_MASK: u64 = 0b11;
const CENSUS_NO: u64 = 1;
const CENSUS_YES: u64 = 2;
const CENSUS_VETO: u64 = 1 << 2;
const CENSUS_REPORTED_SHIFT: u32 = 32;

impl Avx2Census {
    pub const fn new() -> Self {
        Self {
            word: core::sync::atomic::AtomicU64::new(0),
        }
    }

    fn update(&self, f: impl Fn(u64) -> u64) -> u64 {
        use core::sync::atomic::Ordering;
        match self
            .word
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |w| Some(f(w)))
        {
            Ok(prev) | Err(prev) => f(prev),
        }
    }

    /// One CPU's own check. A "no" decides "no" for everyone, at once.
    pub fn report(&self, local_yes: bool) {
        self.update(|w| {
            let reported = (w >> CENSUS_REPORTED_SHIFT).saturating_add(1);
            let mut low = w & ((1 << CENSUS_REPORTED_SHIFT) - 1);
            if !local_yes {
                low = (low & !CENSUS_DECISION_MASK) | CENSUS_VETO | CENSUS_NO;
            }
            (reported << CENSUS_REPORTED_SHIFT) | low
        });
    }

    /// Decide "yes" only if `online` CPUs have reported and none vetoed;
    /// otherwise leave the decision as it is (undecided, or "no" after a veto).
    pub fn publish(&self, online: u32) -> Avx2Decision {
        let w = self.update(|w| {
            let reported = w >> CENSUS_REPORTED_SHIFT;
            let undecided = w & CENSUS_DECISION_MASK == 0;
            if undecided && w & CENSUS_VETO == 0 && reported == u64::from(online) && online > 0 {
                w | CENSUS_YES
            } else {
                w
            }
        });
        Self::decode(w)
    }

    pub fn decision(&self) -> Avx2Decision {
        Self::decode(self.word.load(core::sync::atomic::Ordering::Acquire))
    }

    pub fn reported(&self) -> u32 {
        (self.word.load(core::sync::atomic::Ordering::Acquire) >> CENSUS_REPORTED_SHIFT) as u32
    }

    fn decode(w: u64) -> Avx2Decision {
        match w & CENSUS_DECISION_MASK {
            CENSUS_YES => Avx2Decision::Yes,
            CENSUS_NO => Avx2Decision::No,
            _ => Avx2Decision::Undecided,
        }
    }
}

impl Default for Avx2Census {
    fn default() -> Self {
        Self::new()
    }
}

/// This CPU's own AVX2 check: CPUID AVX/AVX2 + OSXSAVE and this CPU's XCR0.
/// "No" when the AVX2 kernels are not compiled (`phase9-avx2-matmul` off).
pub fn local_avx2_check() -> bool {
    #[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-avx2-matmul")))]
    {
        avx2::runtime_available_uncached()
    }
    #[cfg(not(all(target_arch = "x86_64", any(test, feature = "phase9-avx2-matmul"))))]
    {
        false
    }
}

/// Report the calling CPU to the census (its `enable_sse`, after XCR0).
pub fn report_cpu_avx2() -> bool {
    let yes = local_avx2_check();
    AVX2_CENSUS.report(yes);
    yes
}

/// Publish the census once every online CPU has had the chance to report.
pub fn publish_avx2_decision(online_cpus: u32) -> Avx2Decision {
    AVX2_CENSUS.publish(online_cpus)
}

/// Host tools' single-CPU shortcut (the bench, tests): report this CPU and
/// publish for exactly the CPUs reported so far. The kernel never calls it.
#[allow(dead_code)]
pub fn init_avx2_decision() -> bool {
    report_cpu_avx2();
    AVX2_CENSUS.publish(AVX2_CENSUS.reported()) == Avx2Decision::Yes
}

/// Whether a decision exists (the KAT and the boot breadcrumb).
#[allow(dead_code)]
pub fn avx2_decision_cached() -> bool {
    AVX2_CENSUS.decision() != Avx2Decision::Undecided
}

pub fn q4_k_q8_k_avx2_available() -> bool {
    #[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-avx2-matmul")))]
    {
        avx2::runtime_available()
    }

    #[cfg(not(all(target_arch = "x86_64", any(test, feature = "phase9-avx2-matmul"))))]
    {
        false
    }
}

/// Same contract as `q4_k::dequantize_q4_k`, with an explicit kernel selector.
/// The default scalar `dequantize_q4_k` stays the frozen oracle so the
/// off-build is byte-identical to today. Mirrors
/// `quantize_row_q8_k_with_kernel` / `vec_dot_q4_k_q8_k_with_kernel`.
pub fn dequantize_q4_k_with_kernel(
    block: &[u8],
    kernel: QKMatmulKernel,
) -> Result<[f32; Q4_K_VALUES], QKMatmulError> {
    #[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-avx2-matmul")))]
    {
        if kernel == QKMatmulKernel::AutoAvx2 && avx2::runtime_available() {
            // SAFETY: `runtime_available` checked CPUID AVX/AVX2, OSXSAVE,
            // and XCR0 XMM/YMM state enablement immediately before this
            // target-feature call. Block length is validated inside.
            return unsafe { avx2::dequantize_q4_k(block) };
        }
    }

    let _ = kernel;
    q4_k::dequantize_q4_k(block).map_err(|_| QKMatmulError::Q4KScale)
}

pub fn vec_dot_q4_k_q8_k(q4: &[u8], q8: &[BlockQ8K]) -> Result<f32, QKMatmulError> {
    if q4.len() != q8.len() * Q4_K_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    let mut sum = 0.0f32;
    let mut block_idx = 0usize;
    while block_idx < q8.len() {
        let off = block_idx * Q4_K_BLOCK_BYTES;
        sum += vec_dot_block_q4_k_q8_k(&q4[off..off + Q4_K_BLOCK_BYTES], &q8[block_idx])?;
        block_idx += 1;
    }
    Ok(sum)
}

pub fn vec_dot_q4_k_q8_k_with_kernel(
    q4: &[u8],
    q8: &[BlockQ8K],
    kernel: QKMatmulKernel,
) -> Result<f32, QKMatmulError> {
    if q4.len() != q8.len() * Q4_K_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    #[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-avx2-matmul")))]
    {
        if kernel == QKMatmulKernel::AutoAvx2 && avx2::runtime_available() {
            // SAFETY: `runtime_available` checked CPUID AVX/AVX2, OSXSAVE,
            // and XCR0 XMM/YMM state enablement immediately before this
            // target-feature call. Length was validated above.
            return unsafe { avx2::vec_dot_q4_k_q8_k(q4, q8) };
        }
    }

    let _ = kernel;
    vec_dot_q4_k_q8_k(q4, q8)
}

pub fn vec_dot_q5_0_q8_0(q5: &[u8], q8: &[BlockQ8Zero]) -> Result<f32, QKMatmulError> {
    if q5.len() != q8.len() * Q5_0_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    let mut sum = 0.0f32;
    let mut block_idx = 0usize;
    while block_idx < q8.len() {
        let off = block_idx * Q5_0_BLOCK_BYTES;
        sum += vec_dot_block_q5_0_q8_0(&q5[off..off + Q5_0_BLOCK_BYTES], &q8[block_idx])?;
        block_idx += 1;
    }
    Ok(sum)
}

pub fn vec_dot_q5_k_q8_k(q5: &[u8], q8: &[BlockQ8K]) -> Result<f32, QKMatmulError> {
    if q5.len() != q8.len() * Q5_K_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    let mut sum = 0.0f32;
    let mut block_idx = 0usize;
    while block_idx < q8.len() {
        let off = block_idx * Q5_K_BLOCK_BYTES;
        sum += vec_dot_block_q5_k_q8_k(&q5[off..off + Q5_K_BLOCK_BYTES], &q8[block_idx])?;
        block_idx += 1;
    }
    Ok(sum)
}

pub fn vec_dot_q5_k_q8_k_with_kernel(
    q5: &[u8],
    q8: &[BlockQ8K],
    kernel: QKMatmulKernel,
) -> Result<f32, QKMatmulError> {
    if q5.len() != q8.len() * Q5_K_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }
    let _ = kernel;
    vec_dot_q5_k_q8_k(q5, q8)
}

pub fn vec_dot_q5_0_q8_0_with_kernel(
    q5: &[u8],
    q8: &[BlockQ8Zero],
    kernel: QKMatmulKernel,
) -> Result<f32, QKMatmulError> {
    if q5.len() != q8.len() * Q5_0_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    #[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-avx2-matmul")))]
    {
        if kernel == QKMatmulKernel::AutoAvx2 && avx2::runtime_available() {
            // SAFETY: `runtime_available` checked CPUID AVX/AVX2, OSXSAVE,
            // and XCR0 XMM/YMM state enablement immediately before this
            // target-feature call. Length was validated above.
            return unsafe { avx2::vec_dot_q5_0_q8_0(q5, q8) };
        }
    }

    let _ = kernel;
    vec_dot_q5_0_q8_0(q5, q8)
}

pub fn vec_dot_q6_k_q8_k(q6: &[u8], q8: &[BlockQ8K]) -> Result<f32, QKMatmulError> {
    if q6.len() != q8.len() * Q6_K_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    let mut sum = 0.0f32;
    let mut block_idx = 0usize;
    while block_idx < q8.len() {
        let off = block_idx * Q6_K_BLOCK_BYTES;
        sum += vec_dot_block_q6_k_q8_k(&q6[off..off + Q6_K_BLOCK_BYTES], &q8[block_idx])?;
        block_idx += 1;
    }
    Ok(sum)
}

pub fn vec_dot_q6_k_q8_k_with_kernel(
    q6: &[u8],
    q8: &[BlockQ8K],
    kernel: QKMatmulKernel,
) -> Result<f32, QKMatmulError> {
    if q6.len() != q8.len() * Q6_K_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    #[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-avx2-matmul")))]
    {
        if kernel == QKMatmulKernel::AutoAvx2 && avx2::runtime_available() {
            // SAFETY: `runtime_available` checked CPUID AVX/AVX2, OSXSAVE,
            // and XCR0 XMM/YMM state enablement immediately before this
            // target-feature call. Length was validated above.
            return unsafe { avx2::vec_dot_q6_k_q8_k(q6, q8) };
        }
    }

    let _ = kernel;
    vec_dot_q6_k_q8_k(q6, q8)
}

pub fn vec_dot_q8_0_q8_0(q8_weight: &[u8], q8: &[BlockQ8Zero]) -> Result<f32, QKMatmulError> {
    if q8_weight.len() != q8.len() * Q8_0_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    let mut sum = 0.0f32;
    let mut block_idx = 0usize;
    while block_idx < q8.len() {
        let off = block_idx * Q8_0_BLOCK_BYTES;
        sum += vec_dot_block_q8_0_q8_0(&q8_weight[off..off + Q8_0_BLOCK_BYTES], &q8[block_idx])?;
        block_idx += 1;
    }
    Ok(sum)
}

pub fn vec_dot_q8_0_q8_0_with_kernel(
    q8_weight: &[u8],
    q8: &[BlockQ8Zero],
    kernel: QKMatmulKernel,
) -> Result<f32, QKMatmulError> {
    if q8_weight.len() != q8.len() * Q8_0_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    #[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-avx2-matmul")))]
    {
        if kernel == QKMatmulKernel::AutoAvx2 && avx2::runtime_available() {
            // SAFETY: `runtime_available` checked CPUID AVX/AVX2, OSXSAVE,
            // and XCR0 XMM/YMM state enablement immediately before this
            // target-feature call. Length was validated above.
            return unsafe { avx2::vec_dot_q8_0_q8_0(q8_weight, q8) };
        }
    }

    let _ = kernel;
    vec_dot_q8_0_q8_0(q8_weight, q8)
}

/// Computes `(rows x shared) Q8_K` by `(cols x shared) Q4_K`, with each Q4_K
/// row stored contiguously as raw 144-byte `block_q4_K` blocks.
pub fn matmul_q4_k_q8_k(
    lhs_q8: &[BlockQ8K],
    rhs_q4: &[u8],
    rows: usize,
    cols: usize,
    shared: usize,
    out: &mut [f32],
) -> Result<(), QKMatmulError> {
    matmul_q4_k_q8_k_with_kernel(
        lhs_q8,
        rhs_q4,
        rows,
        cols,
        shared,
        out,
        QKMatmulKernel::Scalar,
    )
}

/// Same shape contract as `matmul_q4_k_q8_k`, with an explicit kernel
/// selector. The default scalar entry point above deliberately remains scalar
/// so Phase 9.2's in-kernel forward path cannot start using YMM state by
/// accident.
pub fn matmul_q4_k_q8_k_with_kernel(
    lhs_q8: &[BlockQ8K],
    rhs_q4: &[u8],
    rows: usize,
    cols: usize,
    shared: usize,
    out: &mut [f32],
    kernel: QKMatmulKernel,
) -> Result<(), QKMatmulError> {
    if rows == 0 || cols == 0 || shared == 0 || !shared.is_multiple_of(Q4_K_VALUES) {
        return Err(QKMatmulError::Shape);
    }
    let blocks_per_dot = shared / Q4_K_VALUES;
    if lhs_q8.len() != rows * blocks_per_dot
        || rhs_q4.len() != cols * blocks_per_dot * Q4_K_BLOCK_BYTES
        || out.len() != rows * cols
    {
        return Err(QKMatmulError::Length);
    }

    let mut row = 0usize;
    while row < rows {
        let lhs_base = row * blocks_per_dot;
        let lhs = &lhs_q8[lhs_base..lhs_base + blocks_per_dot];
        let mut col = 0usize;
        while col < cols {
            let rhs_base = col * blocks_per_dot * Q4_K_BLOCK_BYTES;
            let rhs = &rhs_q4[rhs_base..rhs_base + blocks_per_dot * Q4_K_BLOCK_BYTES];
            out[row * cols + col] = vec_dot_q4_k_q8_k_with_kernel(rhs, lhs, kernel)?;
            col += 1;
        }
        row += 1;
    }
    Ok(())
}

/// Computes `(rows x shared) Q8_0` by `(cols x shared) Q5_0`.
pub fn matmul_q5_0_q8_0(
    lhs_q8: &[BlockQ8Zero],
    rhs_q5: &[u8],
    rows: usize,
    cols: usize,
    shared: usize,
    out: &mut [f32],
) -> Result<(), QKMatmulError> {
    matmul_q5_0_q8_0_with_kernel(
        lhs_q8,
        rhs_q5,
        rows,
        cols,
        shared,
        out,
        QKMatmulKernel::Scalar,
    )
}

/// Computes `(rows x shared) Q8_K` by `(cols x shared) Q5_K`.
pub fn matmul_q5_k_q8_k(
    lhs_q8: &[BlockQ8K],
    rhs_q5: &[u8],
    rows: usize,
    cols: usize,
    shared: usize,
    out: &mut [f32],
) -> Result<(), QKMatmulError> {
    matmul_q5_k_q8_k_with_kernel(
        lhs_q8,
        rhs_q5,
        rows,
        cols,
        shared,
        out,
        QKMatmulKernel::Scalar,
    )
}

pub fn matmul_q5_k_q8_k_with_kernel(
    lhs_q8: &[BlockQ8K],
    rhs_q5: &[u8],
    rows: usize,
    cols: usize,
    shared: usize,
    out: &mut [f32],
    kernel: QKMatmulKernel,
) -> Result<(), QKMatmulError> {
    if rows == 0 || cols == 0 || shared == 0 || !shared.is_multiple_of(Q5_K_VALUES) {
        return Err(QKMatmulError::Shape);
    }
    let blocks_per_dot = shared / Q5_K_VALUES;
    if lhs_q8.len() != rows * blocks_per_dot
        || rhs_q5.len() != cols * blocks_per_dot * Q5_K_BLOCK_BYTES
        || out.len() != rows * cols
    {
        return Err(QKMatmulError::Length);
    }

    let mut row = 0usize;
    while row < rows {
        let lhs_base = row * blocks_per_dot;
        let lhs = &lhs_q8[lhs_base..lhs_base + blocks_per_dot];
        let mut col = 0usize;
        while col < cols {
            let rhs_base = col * blocks_per_dot * Q5_K_BLOCK_BYTES;
            let rhs = &rhs_q5[rhs_base..rhs_base + blocks_per_dot * Q5_K_BLOCK_BYTES];
            out[row * cols + col] = vec_dot_q5_k_q8_k_with_kernel(rhs, lhs, kernel)?;
            col += 1;
        }
        row += 1;
    }
    Ok(())
}

pub fn matmul_q5_0_q8_0_with_kernel(
    lhs_q8: &[BlockQ8Zero],
    rhs_q5: &[u8],
    rows: usize,
    cols: usize,
    shared: usize,
    out: &mut [f32],
    kernel: QKMatmulKernel,
) -> Result<(), QKMatmulError> {
    if rows == 0 || cols == 0 || shared == 0 || !shared.is_multiple_of(Q5_0_VALUES) {
        return Err(QKMatmulError::Shape);
    }
    let blocks_per_dot = shared / Q5_0_VALUES;
    if lhs_q8.len() != rows * blocks_per_dot
        || rhs_q5.len() != cols * blocks_per_dot * Q5_0_BLOCK_BYTES
        || out.len() != rows * cols
    {
        return Err(QKMatmulError::Length);
    }

    let mut row = 0usize;
    #[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-avx2-matmul")))]
    {
        if kernel == QKMatmulKernel::AutoAvx2 && avx2::runtime_available() {
            // SAFETY: `runtime_available` checked CPUID AVX/AVX2, OSXSAVE,
            // and XCR0 XMM/YMM state enablement once for this whole matmul.
            // Shapes and output lengths were validated above.
            return unsafe {
                avx2::matmul_q5_0_q8_0(lhs_q8, rhs_q5, rows, cols, blocks_per_dot, out)
            };
        }
    }
    let _ = kernel;

    while row < rows {
        let lhs_base = row * blocks_per_dot;
        let lhs = &lhs_q8[lhs_base..lhs_base + blocks_per_dot];
        let mut col = 0usize;
        while col < cols {
            let rhs_base = col * blocks_per_dot * Q5_0_BLOCK_BYTES;
            let rhs = &rhs_q5[rhs_base..rhs_base + blocks_per_dot * Q5_0_BLOCK_BYTES];
            out[row * cols + col] = vec_dot_q5_0_q8_0(rhs, lhs)?;
            col += 1;
        }
        row += 1;
    }
    Ok(())
}

/// Computes `(rows x shared) Q8_K` by `(cols x shared) Q6_K`.
pub fn matmul_q6_k_q8_k(
    lhs_q8: &[BlockQ8K],
    rhs_q6: &[u8],
    rows: usize,
    cols: usize,
    shared: usize,
    out: &mut [f32],
) -> Result<(), QKMatmulError> {
    matmul_q6_k_q8_k_with_kernel(
        lhs_q8,
        rhs_q6,
        rows,
        cols,
        shared,
        out,
        QKMatmulKernel::Scalar,
    )
}

pub fn matmul_q6_k_q8_k_with_kernel(
    lhs_q8: &[BlockQ8K],
    rhs_q6: &[u8],
    rows: usize,
    cols: usize,
    shared: usize,
    out: &mut [f32],
    kernel: QKMatmulKernel,
) -> Result<(), QKMatmulError> {
    if rows == 0 || cols == 0 || shared == 0 || !shared.is_multiple_of(Q6_K_VALUES) {
        return Err(QKMatmulError::Shape);
    }
    let blocks_per_dot = shared / Q6_K_VALUES;
    if lhs_q8.len() != rows * blocks_per_dot
        || rhs_q6.len() != cols * blocks_per_dot * Q6_K_BLOCK_BYTES
        || out.len() != rows * cols
    {
        return Err(QKMatmulError::Length);
    }

    let mut row = 0usize;
    while row < rows {
        let lhs_base = row * blocks_per_dot;
        let lhs = &lhs_q8[lhs_base..lhs_base + blocks_per_dot];
        let mut col = 0usize;
        while col < cols {
            let rhs_base = col * blocks_per_dot * Q6_K_BLOCK_BYTES;
            let rhs = &rhs_q6[rhs_base..rhs_base + blocks_per_dot * Q6_K_BLOCK_BYTES];
            out[row * cols + col] = vec_dot_q6_k_q8_k_with_kernel(rhs, lhs, kernel)?;
            col += 1;
        }
        row += 1;
    }
    Ok(())
}

/// Computes `(rows x shared) Q8_0` by `(cols x shared) Q8_0`.
pub fn matmul_q8_0_q8_0(
    lhs_q8: &[BlockQ8Zero],
    rhs_q8: &[u8],
    rows: usize,
    cols: usize,
    shared: usize,
    out: &mut [f32],
) -> Result<(), QKMatmulError> {
    matmul_q8_0_q8_0_with_kernel(
        lhs_q8,
        rhs_q8,
        rows,
        cols,
        shared,
        out,
        QKMatmulKernel::Scalar,
    )
}

pub fn matmul_q8_0_q8_0_with_kernel(
    lhs_q8: &[BlockQ8Zero],
    rhs_q8: &[u8],
    rows: usize,
    cols: usize,
    shared: usize,
    out: &mut [f32],
    kernel: QKMatmulKernel,
) -> Result<(), QKMatmulError> {
    if rows == 0 || cols == 0 || shared == 0 || !shared.is_multiple_of(Q8_0_VALUES) {
        return Err(QKMatmulError::Shape);
    }
    let blocks_per_dot = shared / Q8_0_VALUES;
    // Checked products: a wrapped length would let a bad shape pass these
    // checks and send the unchecked SIMD kernel out of bounds (relay 567,
    // item 3).
    let lhs_len = rows.checked_mul(blocks_per_dot);
    let rhs_len = cols
        .checked_mul(blocks_per_dot)
        .and_then(|blocks| blocks.checked_mul(Q8_0_BLOCK_BYTES));
    let out_len = rows.checked_mul(cols);
    if lhs_len != Some(lhs_q8.len()) || rhs_len != Some(rhs_q8.len()) || out_len != Some(out.len())
    {
        return Err(QKMatmulError::Length);
    }

    // OT-128 C1: the tiled AVX-VNNI kernel, byte-identical to the per-column
    // path below (see `mod vnni` for why). Only for the AutoAvx2 selector, only
    // when compiled, switched on, and every CPU has AVX2 and AVX-VNNI.
    #[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul")))]
    {
        if kernel == QKMatmulKernel::AutoAvx2 && q8_0_vnni_active() {
            // SAFETY: `q8_0_vnni_active` requires both censuses published
            // "yes" (every online CPU has AVX2, AVX-VNNI and XCR0 YMM state)
            // and a passed self-check. The lengths were validated above with
            // checked products: lhs = rows * bpd blocks, rhs = cols * bpd
            // blocks of 34 bytes, out = rows * cols, bpd >= 1.
            unsafe {
                vnni::matmul_q8_0_q8_0(lhs_q8, rhs_q8, rows, cols, blocks_per_dot, out);
            }
            return Ok(());
        }
    }

    matmul_q8_0_q8_0_per_column(lhs_q8, rhs_q8, rows, cols, blocks_per_dot, out, kernel)
}

/// The pre-C1 Q8_0 matmul: one `vec_dot_q8_0_q8_0_with_kernel` per output.
/// Lengths are validated by the caller. This is the reference the C1 kernel is
/// checked against, and what runs when C1 is off or unavailable.
fn matmul_q8_0_q8_0_per_column(
    lhs_q8: &[BlockQ8Zero],
    rhs_q8: &[u8],
    rows: usize,
    cols: usize,
    blocks_per_dot: usize,
    out: &mut [f32],
    kernel: QKMatmulKernel,
) -> Result<(), QKMatmulError> {
    let mut row = 0usize;
    while row < rows {
        let lhs_base = row * blocks_per_dot;
        let lhs = &lhs_q8[lhs_base..lhs_base + blocks_per_dot];
        let mut col = 0usize;
        while col < cols {
            let rhs_base = col * blocks_per_dot * Q8_0_BLOCK_BYTES;
            let rhs = &rhs_q8[rhs_base..rhs_base + blocks_per_dot * Q8_0_BLOCK_BYTES];
            out[row * cols + col] = vec_dot_q8_0_q8_0_with_kernel(rhs, lhs, kernel)?;
            col += 1;
        }
        row += 1;
    }
    Ok(())
}

fn quantize_block_q8_0(input: &[f32], out: &mut BlockQ8Zero) -> Result<(), QKMatmulError> {
    if input.len() != Q8_0_VALUES {
        return Err(QKMatmulError::Length);
    }

    let mut amax = 0.0f32;
    let mut idx = 0usize;
    while idx < Q8_0_VALUES {
        let abs = input[idx].abs();
        if abs > amax {
            amax = abs;
        }
        idx += 1;
    }

    if amax == 0.0 {
        *out = BlockQ8Zero::ZERO;
        return Ok(());
    }

    let d = amax / 127.0f32;
    let id = 1.0f32 / d;
    out.d = f16_bits_to_f32(f32_to_f16_bits(d));
    idx = 0;
    while idx < Q8_0_VALUES {
        let quant = round_away_from_zero(input[idx] * id).clamp(-127, 127);
        out.qs[idx] = quant as i8;
        idx += 1;
    }
    Ok(())
}

fn quantize_block_q8_k(input: &[f32], out: &mut BlockQ8K) -> Result<(), QKMatmulError> {
    if input.len() != Q8_K_VALUES {
        return Err(QKMatmulError::Length);
    }

    let mut max = 0.0f32;
    let mut amax = 0.0f32;
    let mut idx = 0usize;
    while idx < Q8_K_VALUES {
        let value = input[idx];
        let abs = value.abs();
        if abs > amax {
            amax = abs;
            max = value;
        }
        idx += 1;
    }

    if amax == 0.0 {
        *out = BlockQ8K::ZERO;
        return Ok(());
    }

    let iscale = -127.0f32 / max;
    idx = 0;
    while idx < Q8_K_VALUES {
        let quant = nearest_int(iscale * input[idx]).clamp(-127, 127);
        out.qs[idx] = quant as i8;
        idx += 1;
    }

    let mut group = 0usize;
    while group < Q8_K_BSUMS {
        let mut sum = 0i16;
        let mut lane = 0usize;
        while lane < 16 {
            sum += out.qs[group * 16 + lane] as i16;
            lane += 1;
        }
        out.bsums[group] = sum;
        group += 1;
    }
    out.d = 1.0f32 / iscale;
    Ok(())
}

fn vec_dot_block_q4_k_q8_k(q4: &[u8], q8: &BlockQ8K) -> Result<f32, QKMatmulError> {
    if q4.len() != Q4_K_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    let d = f16_bits_to_f32(read_u16_le(q4, 0)) * q8.d;
    let dmin = f16_bits_to_f32(read_u16_le(q4, 2)) * q8.d;
    let scales = &q4[4..4 + Q4_K_SCALE_BYTES];
    let qs = &q4[4 + Q4_K_SCALE_BYTES..Q4_K_BLOCK_BYTES];

    let mut scaled_dot = 0i32;
    let mut min_correction = 0i32;
    let mut sub = 0usize;
    while sub < 8 {
        let (scale, min) =
            q4_k::get_scale_min_k4(sub, scales).map_err(|_| QKMatmulError::Q4KScale)?;
        let mut dot = 0i32;
        let quant_base = (sub / 2) * 32;
        let q8_base = sub * 32;
        let mut lane = 0usize;
        while lane < 32 {
            let packed = qs[quant_base + lane];
            let q4_value = if sub.is_multiple_of(2) {
                packed & 0x0f
            } else {
                packed >> 4
            } as i32;
            dot += q4_value * q8.qs[q8_base + lane] as i32;
            lane += 1;
        }
        scaled_dot += scale as i32 * dot;
        min_correction += min as i32 * q8_bsums_32(q8, sub);
        sub += 1;
    }

    Ok(d * scaled_dot as f32 - dmin * min_correction as f32)
}

fn vec_dot_block_q5_0_q8_0(q5: &[u8], q8: &BlockQ8Zero) -> Result<f32, QKMatmulError> {
    if q5.len() != Q5_0_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    let d = f16_bits_to_f32(read_u16_le(q5, 0)) * q8.d;
    let qh = read_u32_le(q5, 2);
    let qs = &q5[6..Q5_0_BLOCK_BYTES];
    let mut dot = 0i32;
    let mut lane = 0usize;
    while lane < 16 {
        let high = ((qh >> lane) & 1) << 4;
        let quant = ((qs[lane] & 0x0f) as u32 | high) as i32 - 16;
        dot += quant * q8.qs[lane] as i32;
        lane += 1;
    }
    lane = 0;
    while lane < 16 {
        let high = ((qh >> (lane + 16)) & 1) << 4;
        let quant = ((qs[lane] >> 4) as u32 | high) as i32 - 16;
        dot += quant * q8.qs[lane + 16] as i32;
        lane += 1;
    }
    Ok(d * dot as f32)
}

fn vec_dot_block_q5_k_q8_k(q5: &[u8], q8: &BlockQ8K) -> Result<f32, QKMatmulError> {
    if q5.len() != Q5_K_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    let d = f16_bits_to_f32(read_u16_le(q5, 0)) * q8.d;
    let dmin = f16_bits_to_f32(read_u16_le(q5, 2)) * q8.d;
    let scales = &q5[4..4 + Q4_K_SCALE_BYTES];
    let qh = &q5[4 + Q4_K_SCALE_BYTES..4 + Q4_K_SCALE_BYTES + 32];
    let qs = &q5[4 + Q4_K_SCALE_BYTES + 32..Q5_K_BLOCK_BYTES];

    let mut scaled_dot = 0i32;
    let mut min_correction = 0i32;
    let mut sub = 0usize;
    while sub < 8 {
        let (scale, min) =
            q4_k::get_scale_min_k4(sub, scales).map_err(|_| QKMatmulError::Q4KScale)?;
        let quant_base = (sub / 2) * 32;
        let q8_base = sub * 32;
        let high_mask = 1u8 << sub;
        let mut dot = 0i32;
        let mut lane = 0usize;
        while lane < 32 {
            let packed = qs[quant_base + lane];
            let low = if sub.is_multiple_of(2) {
                packed & 0x0f
            } else {
                packed >> 4
            };
            let quant = i32::from(low) + if qh[lane] & high_mask != 0 { 16 } else { 0 };
            dot += quant * q8.qs[q8_base + lane] as i32;
            lane += 1;
        }
        scaled_dot += scale as i32 * dot;
        min_correction += min as i32 * q8_bsums_32(q8, sub);
        sub += 1;
    }

    Ok(d * scaled_dot as f32 - dmin * min_correction as f32)
}

fn vec_dot_block_q6_k_q8_k(q6: &[u8], q8: &BlockQ8K) -> Result<f32, QKMatmulError> {
    if q6.len() != Q6_K_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    let mut unpacked = [0i8; Q6_K_VALUES];
    unpack_q6_k(q6, &mut unpacked)?;
    let scales = &q6[192..208];
    let d = f16_bits_to_f32(read_u16_le(q6, 208)) * q8.d;
    let mut aux32 = [0i32; 8];
    let mut group = 0usize;
    while group < 16 {
        let scale = scales[group] as i8 as i32;
        let base = group * 16;
        let mut lane = 0usize;
        while lane < 16 {
            aux32[lane % 8] += scale * unpacked[base + lane] as i32 * q8.qs[base + lane] as i32;
            lane += 1;
        }
        group += 1;
    }

    let mut sum = 0.0f32;
    let mut lane = 0usize;
    while lane < aux32.len() {
        sum += d * aux32[lane] as f32;
        lane += 1;
    }
    Ok(sum)
}

fn vec_dot_block_q8_0_q8_0(q8_weight: &[u8], q8: &BlockQ8Zero) -> Result<f32, QKMatmulError> {
    if q8_weight.len() != Q8_0_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    let d = f16_bits_to_f32(read_u16_le(q8_weight, 0)) * q8.d;
    let qs = &q8_weight[2..Q8_0_BLOCK_BYTES];
    let mut dot = 0i32;
    let mut lane = 0usize;
    while lane < Q8_0_VALUES {
        dot += qs[lane] as i8 as i32 * q8.qs[lane] as i32;
        lane += 1;
    }
    Ok(d * dot as f32)
}

fn unpack_q6_k(q6: &[u8], out: &mut [i8; Q6_K_VALUES]) -> Result<(), QKMatmulError> {
    if q6.len() != Q6_K_BLOCK_BYTES {
        return Err(QKMatmulError::Length);
    }

    let ql = &q6[0..128];
    let qh = &q6[128..192];
    let mut ql_base = 0usize;
    let mut qh_base = 0usize;
    let mut out_base = 0usize;
    while ql_base < 128 {
        let mut lane = 0usize;
        while lane < 32 {
            let high = qh[qh_base + lane];
            let low_a = ql[ql_base + lane];
            let low_b = ql[ql_base + 32 + lane];
            out[out_base + lane] = (((low_a & 0x0f) | ((high & 0x03) << 4)) as i8) - 32;
            out[out_base + lane + 32] = (((low_b & 0x0f) | (((high >> 2) & 0x03) << 4)) as i8) - 32;
            out[out_base + lane + 64] = (((low_a >> 4) | (((high >> 4) & 0x03) << 4)) as i8) - 32;
            out[out_base + lane + 96] = (((low_b >> 4) | (((high >> 6) & 0x03) << 4)) as i8) - 32;
            lane += 1;
        }
        ql_base += 64;
        qh_base += 32;
        out_base += 128;
    }
    Ok(())
}

fn q8_bsums_32(q8: &BlockQ8K, sub: usize) -> i32 {
    q8.bsums[sub * 2] as i32 + q8.bsums[sub * 2 + 1] as i32
}

/// OT-128 C1: the tiled AVX-VNNI Q8_0 x Q8_0 matmul.
///
/// **Why the bytes equal the per-column path.** For one output (activation row
/// `r`, weight row `c`) the per-column path computes, block by block in order:
///
/// ```text
/// dot_b  = sum over 32 lanes of (w as i8 as i32) * (a as i32)       exact i32
/// d_b    = f16_to_f32(w.scale) * a.d                                 one f32 multiply
/// sum    = sum + d_b * (dot_b as f32)                                one f32 multiply, one f32 add
/// ```
///
/// starting from `sum = +0.0`. This kernel computes the same three things for
/// four weight rows at once, one row per SSE lane, in the same block order:
/// - `dot_b` is an integer, so how it is computed doesn't matter as long as it is
///   exact. `vpdpbusd` multiplies unsigned by signed bytes, so the weight byte is
///   biased: `w ^ 0x80` is `w + 128` as an unsigned byte (0..=255), and
///   `sum((w + 128) * a) - 128 * sum(a) = sum(w * a)`. Bounds: each `vpdpbusd`
///   lane adds 4 products of at most 255 * 128, and the lanes of one block hold
///   at most 32 * 255 * 128 = 1,044,480, far inside i32, with no saturation
///   (`vpdpbusd` wraps, it doesn't saturate, and nothing comes near wrapping).
///   This holds for every byte value, `-128` included, so it assumes nothing
///   about the quantizer's clamp. The corrected `dot_b` is at most
///   32 * 128 * 128 = 524,288 in magnitude, below 2^24, so `dot_b as f32` is
///   exact in both paths (`cvtdq2ps` and `as f32` round the same way, and here
///   nothing rounds).
/// - `f16_to_f32` is exact for every input (f32 holds every f16 value). The
///   vector form below is the integer bit-shuffle with one exact subtraction for
///   f16 subnormals, checked against `f16_bits_to_f32` on all 65,536 inputs.
/// - The two multiplies and the add are single IEEE-754 binary32 operations
///   (`mulps`, `addps`, round-to-nearest-even, no fused multiply-add), with the
///   same operands in the same order as the scalar code, lane by lane. Each lane
///   keeps its own running sum, so the per-output order of additions is today's.
///
/// Columns that don't fill a tile of four go through the per-column AVX2 dot.
#[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-vnni-matmul")))]
mod vnni {
    use core::arch::x86_64::{
        __cpuid_count, __m128, __m128i, __m256i, _mm_add_epi32, _mm_add_ps, _mm_and_si128,
        _mm_andnot_si128, _mm_castps_si128, _mm_castsi128_ps, _mm_cmpeq_epi32, _mm_cvtepi32_ps,
        _mm_mul_ps, _mm_or_si128, _mm_set_epi32, _mm_set1_epi32, _mm_set1_ps, _mm_setzero_ps,
        _mm_slli_epi32, _mm_storeu_ps, _mm_sub_ps, _mm256_castsi256_si128, _mm256_dpbusd_avx_epi32,
        _mm256_extracti128_si256, _mm256_hadd_epi32, _mm256_loadu_si256, _mm256_set1_epi8,
        _mm256_setzero_si256, _mm256_slli_epi32, _mm256_sub_epi32, _mm256_xor_si256,
    };

    use super::{BlockQ8Zero, Q8_0_BLOCK_BYTES};

    /// CPUID.(EAX=7,ECX=1):EAX bit 4, AVX-VNNI (the VEX-encoded `vpdpbusd`).
    const CPUID_7_1_EAX_AVX_VNNI: u32 = 1 << 4;

    /// This CPU: the AVX2 check (CPUID AVX/AVX2, OSXSAVE, XCR0 XMM|YMM; it
    /// already confirmed leaf 7 exists), then leaf 7 subleaf 1 present and its
    /// AVX-VNNI bit. AVX-VNNI uses only YMM state, which the AVX2 check proved.
    pub(super) fn runtime_available_uncached() -> bool {
        if !super::avx2::runtime_available_uncached() {
            return false;
        }
        // Leaf 7 subleaf 0 EAX is the highest valid subleaf.
        if __cpuid_count(7, 0).eax < 1 {
            return false;
        }
        __cpuid_count(7, 1).eax & CPUID_7_1_EAX_AVX_VNNI != 0
    }

    /// Four f16 bit patterns (low 16 bits of each lane) to f32, exactly.
    /// Normal and infinite/NaN inputs are a pure bit rearrangement; zero and
    /// subnormals go through one subtraction whose operands and result are
    /// exactly representable (no rounding, no dependence on MXCSR).
    #[target_feature(enable = "avx2")]
    pub(super) fn f16x4_to_f32(h: __m128i) -> __m128 {
        let shifted_exp = _mm_set1_epi32(0x7c00 << 13);
        let em = _mm_slli_epi32(_mm_and_si128(h, _mm_set1_epi32(0x7fff)), 13);
        let exp = _mm_and_si128(em, shifted_exp);
        let mut o = _mm_add_epi32(em, _mm_set1_epi32((127 - 15) << 23));
        // Inf/NaN: exponent all ones -> f32 exponent all ones.
        let is_inf = _mm_cmpeq_epi32(exp, shifted_exp);
        o = _mm_add_epi32(o, _mm_and_si128(is_inf, _mm_set1_epi32((128 - 16) << 23)));
        // Zero/subnormal: renormalise through 2^-14 scaling, exactly.
        let is_sub = _mm_cmpeq_epi32(exp, _mm_set1_epi32(0));
        let o_sub = _mm_castps_si128(_mm_sub_ps(
            _mm_castsi128_ps(_mm_add_epi32(o, _mm_set1_epi32(1 << 23))),
            _mm_castsi128_ps(_mm_set1_epi32(113 << 23)),
        ));
        o = _mm_or_si128(_mm_and_si128(is_sub, o_sub), _mm_andnot_si128(is_sub, o));
        let sign = _mm_slli_epi32(_mm_and_si128(h, _mm_set1_epi32(0x8000)), 16);
        _mm_castsi128_ps(_mm_or_si128(o, sign))
    }

    /// SAFETY: the caller must prove AVX2, AVX-VNNI and XCR0 YMM state on this
    /// CPU, and that `lhs.len() == rows * bpd`, `rhs.len() == cols * bpd * 34`,
    /// `out.len() == rows * cols` and `bpd >= 1`.
    #[target_feature(enable = "avx2,avxvnni")]
    pub(super) unsafe fn matmul_q8_0_q8_0(
        lhs: &[BlockQ8Zero],
        rhs: &[u8],
        rows: usize,
        cols: usize,
        bpd: usize,
        out: &mut [f32],
    ) {
        let row_bytes = bpd * Q8_0_BLOCK_BYTES;
        let zero = _mm256_setzero_si256();
        let flip = _mm256_set1_epi8(0x80u8 as i8);
        let ones = _mm256_set1_epi8(1);
        let tiled_cols = cols - cols % 4;
        let mut row = 0usize;
        while row < rows {
            let act = &lhs[row * bpd..(row + 1) * bpd];
            let mut col = 0usize;
            while col < tiled_cols {
                // SAFETY: col + 3 < cols, so the four weight rows starting at
                // col * row_bytes lie inside `rhs` (length cols * row_bytes).
                let base = unsafe { rhs.as_ptr().add(col * row_bytes) };
                let mut sum = _mm_setzero_ps();
                let mut b = 0usize;
                while b < bpd {
                    let blk = &act[b];
                    // SAFETY: `blk.qs` is 32 readable bytes.
                    let a = unsafe { _mm256_loadu_si256(blk.qs.as_ptr().cast::<__m256i>()) };
                    // 128 * sum(a), lane-wise, exact.
                    let corr = _mm256_slli_epi32(_mm256_dpbusd_avx_epi32(zero, ones, a), 7);
                    // SAFETY: b < bpd, so each block (2 scale bytes + 32 quants)
                    // of each of the four rows is inside `rhs`.
                    let (p0, p1, p2, p3) = unsafe {
                        let p0 = base.add(b * Q8_0_BLOCK_BYTES);
                        (
                            p0,
                            p0.add(row_bytes),
                            p0.add(2 * row_bytes),
                            p0.add(3 * row_bytes),
                        )
                    };
                    // SAFETY: as above; unaligned loads are allowed.
                    let (w0, w1, w2, w3) = unsafe {
                        (
                            _mm256_loadu_si256(p0.add(2).cast::<__m256i>()),
                            _mm256_loadu_si256(p1.add(2).cast::<__m256i>()),
                            _mm256_loadu_si256(p2.add(2).cast::<__m256i>()),
                            _mm256_loadu_si256(p3.add(2).cast::<__m256i>()),
                        )
                    };
                    let d0 = _mm256_sub_epi32(
                        _mm256_dpbusd_avx_epi32(zero, _mm256_xor_si256(w0, flip), a),
                        corr,
                    );
                    let d1 = _mm256_sub_epi32(
                        _mm256_dpbusd_avx_epi32(zero, _mm256_xor_si256(w1, flip), a),
                        corr,
                    );
                    let d2 = _mm256_sub_epi32(
                        _mm256_dpbusd_avx_epi32(zero, _mm256_xor_si256(w2, flip), a),
                        corr,
                    );
                    let d3 = _mm256_sub_epi32(
                        _mm256_dpbusd_avx_epi32(zero, _mm256_xor_si256(w3, flip), a),
                        corr,
                    );
                    // [d0, d1, d2, d3] as four i32 (see the layout note in the PR).
                    let h = _mm256_hadd_epi32(_mm256_hadd_epi32(d0, d1), _mm256_hadd_epi32(d2, d3));
                    let dots: __m128i =
                        _mm_add_epi32(_mm256_castsi256_si128(h), _mm256_extracti128_si256(h, 1));
                    // SAFETY: each pointer names a block's 2 scale bytes.
                    let scales = unsafe {
                        _mm_set_epi32(
                            i32::from(p3.cast::<u16>().read_unaligned().to_le()),
                            i32::from(p2.cast::<u16>().read_unaligned().to_le()),
                            i32::from(p1.cast::<u16>().read_unaligned().to_le()),
                            i32::from(p0.cast::<u16>().read_unaligned().to_le()),
                        )
                    };
                    let d = _mm_mul_ps(f16x4_to_f32(scales), _mm_set1_ps(blk.d));
                    sum = _mm_add_ps(sum, _mm_mul_ps(d, _mm_cvtepi32_ps(dots)));
                    b += 1;
                }
                let mut lanes = [0f32; 4];
                // SAFETY: `lanes` is 16 writable bytes.
                unsafe { _mm_storeu_ps(lanes.as_mut_ptr(), sum) };
                out[row * cols + col..row * cols + col + 4].copy_from_slice(&lanes);
                col += 4;
            }
            while col < cols {
                let w = &rhs[col * row_bytes..(col + 1) * row_bytes];
                // SAFETY: AVX2/XCR0 was proven by the caller; lengths match.
                out[row * cols + col] =
                    unsafe { super::avx2::vec_dot_q8_0_q8_0(w, act) }.unwrap_or(f32::NAN);
                col += 1;
            }
            row += 1;
        }
    }
}

#[cfg(all(test, target_arch = "x86_64"))]
mod vnni_tests {
    use super::*;

    fn xorshift(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }

    /// The bias identity C1 relies on, exhaustively over every byte pair:
    /// ((w ^ 0x80) as u8) * a - 128 * a == w * a.
    #[test]
    fn ot128_c1_bias_identity_all_byte_pairs() {
        for w in i8::MIN..=i8::MAX {
            for a in i8::MIN..=i8::MAX {
                let biased = i32::from((w as u8) ^ 0x80) * i32::from(a) - 128 * i32::from(a);
                assert_eq!(biased, i32::from(w) * i32::from(a), "w={w} a={a}");
            }
        }
    }

    /// The vector f16 -> f32 conversion equals the scalar one on all 65,536 inputs.
    #[test]
    fn ot128_c1_f16_conversion_exhaustive() {
        if !local_avx2_check() {
            eprintln!("SKIPPED ot128_c1_f16_conversion_exhaustive: no AVX2 on this host");
            return;
        }
        use core::arch::x86_64::{_mm_set_epi32, _mm_storeu_ps};
        let mut h = 0u32;
        while h <= 0xffff {
            // SAFETY: AVX2 checked above; `out` is 16 writable bytes.
            let out = unsafe {
                let v = vnni::f16x4_to_f32(_mm_set_epi32(
                    (h + 3).min(0xffff) as i32,
                    (h + 2).min(0xffff) as i32,
                    (h + 1).min(0xffff) as i32,
                    h as i32,
                ));
                let mut out = [0f32; 4];
                _mm_storeu_ps(out.as_mut_ptr(), v);
                out
            };
            for (k, got) in out.iter().enumerate() {
                let bits = (h + k as u32).min(0xffff) as u16;
                assert_eq!(
                    got.to_bits(),
                    f16_bits_to_f32(bits).to_bits(),
                    "f16 bits {bits:#06x}"
                );
            }
            h += 4;
        }
    }

    fn random_weights(cols: usize, bpd: usize, seed: &mut u64, edge_scales: bool) -> Vec<u8> {
        let mut w = vec![0u8; cols * bpd * Q8_0_BLOCK_BYTES];
        for (i, block) in w.chunks_mut(Q8_0_BLOCK_BYTES).enumerate() {
            let r = xorshift(seed);
            let scale: u16 = if edge_scales {
                [
                    0x0000,
                    0x8000,
                    0x0001,
                    0x03ff,
                    0x0400,
                    0x7bff,
                    0x3c00,
                    0x2e66,
                    r as u16 & 0x7bff,
                ][i % 9]
            } else {
                // Typical model scales: normal f16 around 1e-3 .. 1e-1.
                0x1800 + (r as u16 % 0x1000)
            };
            block[..2].copy_from_slice(&scale.to_le_bytes());
            for q in block[2..].iter_mut() {
                *q = xorshift(seed) as u8;
            }
            if i % 13 == 0 {
                block[2] = 0x80; // -128 in the weight bytes
            }
        }
        w
    }

    fn random_activations(rows: usize, bpd: usize, seed: &mut u64) -> Vec<BlockQ8Zero> {
        let mut x = vec![0f32; rows * bpd * Q8_0_VALUES];
        for v in x.iter_mut() {
            *v = ((xorshift(seed) % 20001) as f32 - 10000.0) * 1.0e-4;
        }
        let mut out = vec![BlockQ8Zero::ZERO; rows * bpd];
        for r in 0..rows {
            quantize_row_q8_0(
                &x[r * bpd * Q8_0_VALUES..(r + 1) * bpd * Q8_0_VALUES],
                &mut out[r * bpd..(r + 1) * bpd],
            )
            .unwrap();
        }
        out
    }

    fn check_equal(rows: usize, cols: usize, shared: usize, seed: &mut u64, edge: bool) {
        let bpd = shared / Q8_0_VALUES;
        let w = random_weights(cols, bpd, seed, edge);
        let a = random_activations(rows, bpd, seed);
        let mut scalar = vec![0f32; rows * cols];
        let mut tiled = vec![0f32; rows * cols];
        matmul_q8_0_q8_0_with_kernel(
            &a,
            &w,
            rows,
            cols,
            shared,
            &mut scalar,
            QKMatmulKernel::Scalar,
        )
        .unwrap();
        // SAFETY: the caller checked AVX2 + AVX-VNNI; lengths match by construction.
        unsafe { vnni::matmul_q8_0_q8_0(&a, &w, rows, cols, bpd, &mut tiled) };
        for i in 0..rows * cols {
            assert_eq!(
                tiled[i].to_bits(),
                scalar[i].to_bits(),
                "shape rows={rows} cols={cols} shared={shared} index {i}: tiled={} scalar={}",
                tiled[i],
                scalar[i]
            );
        }
    }

    /// Byte equality with today's path for every Q8_0 matrix shape of the
    /// Qwen2.5 0.5B/1.5B/3B/7B layers (q, k/v, o, gate/up, down) and the 0.5B
    /// lm_head, with 1 and 3 activation rows, plus edge scales and odd column counts.
    #[test]
    fn ot128_c1_tiled_equals_per_column_all_model_shapes() {
        if !local_vnni_check() {
            eprintln!(
                "SKIPPED ot128_c1_tiled_equals_per_column_all_model_shapes: no AVX-VNNI on this host"
            );
            return;
        }
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        // (hidden, kv, ffn) for 0.5B, 1.5B, 3B, 7B.
        let models = [
            (896, 128, 4864),
            (1536, 256, 8960),
            (2048, 256, 11008),
            (3584, 512, 18944),
        ];
        for &(h, kv, ff) in &models {
            for &(shared, cols) in &[(h, h), (h, kv), (h, ff), (ff, h)] {
                check_equal(1, cols, shared, &mut seed, false);
            }
            check_equal(3, kv, h, &mut seed, false);
        }
        check_equal(1, 151936, 896, &mut seed, false); // 0.5B lm_head
        for cols in 1..=9 {
            check_equal(2, cols, 64, &mut seed, true);
        }
        for _ in 0..200 {
            let cols = 1 + (xorshift(&mut seed) % 37) as usize;
            let shared = 32 * (1 + (xorshift(&mut seed) % 24) as usize);
            let rows = 1 + (xorshift(&mut seed) % 4) as usize;
            check_equal(rows, cols, shared, &mut seed, true);
        }
    }

    /// The kill-switch: switched off, `AutoAvx2` is the per-column path, equal
    /// to today's scalar bytes; switched on and active, it equals them too.
    #[test]
    fn ot128_c1_kill_switch_off_equals_today() {
        let mut seed = 0x51u64;
        let (rows, cols, shared) = (2usize, 11usize, 256usize);
        let bpd = shared / Q8_0_VALUES;
        let w = random_weights(cols, bpd, &mut seed, true);
        let a = random_activations(rows, bpd, &mut seed);
        let mut scalar = vec![0f32; rows * cols];
        matmul_q8_0_q8_0_with_kernel(
            &a,
            &w,
            rows,
            cols,
            shared,
            &mut scalar,
            QKMatmulKernel::Scalar,
        )
        .unwrap();
        let mut off = vec![0f32; rows * cols];
        matmul_q8_0_q8_0_per_column(&a, &w, rows, cols, bpd, &mut off, QKMatmulKernel::AutoAvx2)
            .unwrap();
        assert!(
            off.iter()
                .zip(&scalar)
                .all(|(x, y)| x.to_bits() == y.to_bits())
        );
        let mut auto = vec![0f32; rows * cols];
        matmul_q8_0_q8_0_with_kernel(
            &a,
            &w,
            rows,
            cols,
            shared,
            &mut auto,
            QKMatmulKernel::AutoAvx2,
        )
        .unwrap();
        assert!(
            auto.iter()
                .zip(&scalar)
                .all(|(x, y)| x.to_bits() == y.to_bits())
        );
        // With both censuses published, the self-check runs (on a VNNI host)
        // and must pass; the kernel is then active and still byte-identical.
        init_avx2_decision();
        init_vnni_decision();
        assert!(
            q8_0_vnni_self_check(),
            "boot self-check must pass on this host"
        );
        assert_eq!(q8_0_vnni_active(), local_vnni_check());
        let mut checked = vec![0f32; rows * cols];
        matmul_q8_0_q8_0_with_kernel(
            &a,
            &w,
            rows,
            cols,
            shared,
            &mut checked,
            QKMatmulKernel::AutoAvx2,
        )
        .unwrap();
        assert!(
            checked
                .iter()
                .zip(&scalar)
                .all(|(x, y)| x.to_bits() == y.to_bits())
        );
    }

    /// Relay 567 item 5: the switch starts unchecked (unusable); a pass makes it
    /// usable; the operator switch turns it off and on; a failed check latches,
    /// and neither the switch nor a later pass revives it.
    #[test]
    fn ot128_c1_switch_latches_a_failed_check() {
        let switch = VnniSwitch::new();
        assert!(!switch.usable(), "unchecked must not be usable");
        switch.set_enabled(true);
        assert!(!switch.usable(), "the switch alone must not enable it");
        assert!(switch.record_check(true));
        assert!(switch.usable());
        switch.set_enabled(false);
        assert!(!switch.usable());
        switch.set_enabled(true);
        assert!(switch.usable());
        assert!(!switch.record_check(false));
        assert!(switch.failed());
        assert!(!switch.usable());
        switch.set_enabled(true);
        assert!(!switch.usable(), "a failed check must stay off");
        assert!(
            !switch.record_check(true),
            "a later pass must not revive it"
        );
        assert!(!switch.usable());
        // A failure before any pass latches too.
        let fresh = VnniSwitch::new();
        assert!(!fresh.record_check(false));
        assert!(!fresh.record_check(true));
        assert!(!fresh.usable());
    }

    /// Relay 584 item 3: the C1 switch and its result recording stay private to
    /// this module, so only the self-check can mark the kernel checked. Fails
    /// if any of them is made public again.
    #[test]
    fn c1_switch_stays_private() {
        let src = include_str!("qk_matmul.rs");
        for banned in [
            ["pub", " struct VnniSwitch"].concat(),
            ["pub", " static Q8_0_VNNI_SWITCH"].concat(),
            ["pub", " fn record_check"].concat(),
            ["pub(crate)", " struct VnniSwitch"].concat(),
            ["pub(crate)", " static Q8_0_VNNI_SWITCH"].concat(),
            ["pub(crate)", " fn record_check"].concat(),
            ["pub(super)", " fn record_check"].concat(),
        ] {
            assert!(!src.contains(&banned), "must stay private: {banned:?}");
        }
        // The guard reads the real source: the private forms are present.
        assert!(src.contains(&["\n", "struct VnniSwitch {"].concat()));
        assert!(src.contains(&["\nstatic", " Q8_0_VNNI_SWITCH"].concat()));
        assert!(src.contains(&["    fn", " record_check(&self"].concat()));
    }

    /// Relay 567 item 1: an incomplete census is "no", even when every CPU that
    /// did report said yes; a published yes on both is required, and any "no"
    /// vetoes.
    #[test]
    fn ot128_c1_needs_both_censuses_published() {
        let (avx2, vnni) = (Avx2Census::new(), Avx2Census::new());
        assert!(!vnni_censuses_agree(&avx2, &vnni), "nothing reported");
        avx2.report(true);
        vnni.report(true);
        // Two CPUs expected, one reported: still undecided, so not usable.
        assert_eq!(avx2.publish(2), Avx2Decision::Undecided);
        assert_eq!(vnni.publish(2), Avx2Decision::Undecided);
        assert!(!vnni_censuses_agree(&avx2, &vnni));
        avx2.report(true);
        assert_eq!(avx2.publish(2), Avx2Decision::Yes);
        assert!(!vnni_censuses_agree(&avx2, &vnni), "VNNI census undecided");
        vnni.report(true);
        assert_eq!(vnni.publish(2), Avx2Decision::Yes);
        assert!(vnni_censuses_agree(&avx2, &vnni));
        // One CPU without VNNI vetoes the VNNI census.
        let (a2, v2) = (Avx2Census::new(), Avx2Census::new());
        a2.report(true);
        a2.report(true);
        v2.report(true);
        v2.report(false);
        assert_eq!(a2.publish(2), Avx2Decision::Yes);
        assert_eq!(v2.publish(2), Avx2Decision::No);
        assert!(!vnni_censuses_agree(&a2, &v2));
    }

    /// Relay 567 item 3: shapes whose length products overflow are rejected
    /// before any kernel runs (the reviewer's input, and the other products).
    #[test]
    fn ot128_c1_overflowing_shapes_are_rejected() {
        let lhs = [BlockQ8Zero::ZERO; 2];
        let mut empty: [f32; 0] = [];
        for kernel in [QKMatmulKernel::AutoAvx2, QKMatmulKernel::Scalar] {
            // cols * 34 and rows * cols both wrap to zero.
            assert_eq!(
                matmul_q8_0_q8_0_with_kernel(&lhs, &[], 2, 1usize << 63, 32, &mut empty, kernel),
                Err(QKMatmulError::Length)
            );
            // rows * blocks wraps.
            assert_eq!(
                matmul_q8_0_q8_0_with_kernel(&[], &[], 1usize << 63, 1, 64, &mut empty, kernel),
                Err(QKMatmulError::Length)
            );
            // cols * blocks fits, times 34 wraps.
            let cols = usize::MAX / 34 + 1;
            assert_eq!(
                matmul_q8_0_q8_0_with_kernel(&lhs, &[], 1, cols, 32, &mut empty, kernel),
                Err(QKMatmulError::Length)
            );
        }
    }

    /// Coverage, not a regression test (relay 584 item 4): relay 567 item 2's
    /// gaps, more than four activation rows and raw activation bytes of -128
    /// (never produced by quantization, but a valid block), through the tiled
    /// kernel against the scalar path. It needs an AVX-VNNI host and skips
    /// elsewhere.
    #[test]
    fn ot128_c1_more_rows_and_minus_128_activations() {
        if !local_vnni_check() {
            eprintln!(
                "SKIPPED ot128_c1_more_rows_and_minus_128_activations: no AVX-VNNI on this host"
            );
            return;
        }
        let mut seed = 0x77u64;
        for rows in 5..=9 {
            check_equal(rows, 13, 96, &mut seed, true);
        }
        let (rows, cols, bpd) = (3usize, 6usize, 4usize);
        let w = random_weights(cols, bpd, &mut seed, true);
        let mut a = random_activations(rows, bpd, &mut seed);
        for (i, block) in a.iter_mut().enumerate() {
            for lane in 0..Q8_0_VALUES {
                if (i + lane) % 3 == 0 {
                    block.qs[lane] = -128;
                }
            }
        }
        let mut scalar = vec![0f32; rows * cols];
        matmul_q8_0_q8_0_with_kernel(
            &a,
            &w,
            rows,
            cols,
            bpd * Q8_0_VALUES,
            &mut scalar,
            QKMatmulKernel::Scalar,
        )
        .unwrap();
        let mut tiled = vec![0f32; rows * cols];
        // SAFETY: `local_vnni_check` proved AVX2, AVX-VNNI and XCR0 YMM on
        // this host thread; lengths are rows * bpd, cols * bpd * 34, rows * cols.
        unsafe { vnni::matmul_q8_0_q8_0(&a, &w, rows, cols, bpd, &mut tiled) };
        assert!(
            tiled
                .iter()
                .zip(&scalar)
                .all(|(x, y)| x.to_bits() == y.to_bits())
        );
    }
}

#[cfg(all(target_arch = "x86_64", any(test, feature = "phase9-avx2-matmul")))]
mod avx2 {
    use core::arch::x86_64::{
        __cpuid, __cpuid_count, __m128i, __m256i, _mm_loadu_si128, _mm256_add_epi32, _mm256_add_ps,
        _mm256_and_si256, _mm256_castps_si256, _mm256_cvtepi8_epi16, _mm256_cvtepi16_epi32,
        _mm256_cvtepi32_ps, _mm256_loadu_ps, _mm256_loadu_si256, _mm256_madd_epi16,
        _mm256_maddubs_epi16, _mm256_max_epi32, _mm256_min_epi32, _mm256_mul_ps, _mm256_set1_epi8,
        _mm256_set1_epi16, _mm256_set1_epi32, _mm256_set1_ps, _mm256_setzero_si256,
        _mm256_srli_epi16, _mm256_srli_epi32, _mm256_storeu_ps, _mm256_storeu_si256,
        _mm256_sub_epi32, _mm256_sub_ps, _xgetbv,
    };

    use super::{
        BlockQ8K, BlockQ8Zero, Q4_K_BLOCK_BYTES, Q4_K_SCALE_BYTES, Q4_K_VALUES, Q5_0_BLOCK_BYTES,
        Q6_K_BLOCK_BYTES, Q8_0_BLOCK_BYTES, Q8_0_VALUES, QKMatmulError, f16_bits_to_f32,
    };
    use super::{q4_k, q8_bsums_32, read_u16_le, read_u32_le};

    const CPUID_ECX_OSXSAVE: u32 = 1 << 27;
    const CPUID_ECX_AVX: u32 = 1 << 28;
    const CPUID_EBX_AVX2: u32 = 1 << 5;
    const XCR0_XMM_YMM: u64 = 0b110;

    /// The census decision once one exists, else this CPU's own check.
    pub(super) fn runtime_available() -> bool {
        match super::AVX2_CENSUS.decision() {
            super::Avx2Decision::No => false,
            super::Avx2Decision::Yes => true,
            super::Avx2Decision::Undecided => runtime_available_uncached(),
        }
    }

    /// CPUID AVX/AVX2 + OSXSAVE, and XCR0 XMM|YMM enabled on this CPU.
    pub(super) fn runtime_available_uncached() -> bool {
        let leaf1 = __cpuid(1);
        if leaf1.ecx & (CPUID_ECX_OSXSAVE | CPUID_ECX_AVX) != CPUID_ECX_OSXSAVE | CPUID_ECX_AVX {
            return false;
        }

        // SAFETY: CPUID reported OSXSAVE, so XGETBV is valid. Requiring both
        // XMM and YMM bits prevents executing AVX2 when the OS/kernel has not
        // enabled extended vector-state management.
        let xcr0 = unsafe { _xgetbv(0) };
        if xcr0 & XCR0_XMM_YMM != XCR0_XMM_YMM {
            return false;
        }

        // OT-123 item 2(e): leaf 7 only where the CPU has it (max basic leaf
        // >= 7). Above the max leaf, AMD returns zeros but Intel repeats the
        // highest leaf, whose EBX could carry any bit.
        if __cpuid(0).eax < 7 {
            return false;
        }
        let leaf7 = __cpuid_count(7, 0);
        leaf7.ebx & CPUID_EBX_AVX2 != 0
    }

    /// SAFETY: Same AVX2/XCR0 precondition as `vec_dot_q4_k_q8_k`.
    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn vec_dot_q5_0_q8_0(
        q5: &[u8],
        q8: &[BlockQ8Zero],
    ) -> Result<f32, QKMatmulError> {
        if q5.len() != q8.len() * Q5_0_BLOCK_BYTES {
            return Err(QKMatmulError::Length);
        }

        let mut sum = 0.0f32;
        let mut block_idx = 0usize;
        while block_idx < q8.len() {
            let off = block_idx * Q5_0_BLOCK_BYTES;
            // SAFETY: Same AVX2/XCR0 precondition was required to enter this
            // function and therefore also holds for the per-block helper.
            sum += unsafe {
                vec_dot_block_q5_0_q8_0(&q5[off..off + Q5_0_BLOCK_BYTES], &q8[block_idx])
            }?;
            block_idx += 1;
        }
        Ok(sum)
    }

    /// SAFETY: Same AVX2/XCR0 precondition as `vec_dot_q5_0_q8_0`.
    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn matmul_q5_0_q8_0(
        lhs_q8: &[BlockQ8Zero],
        rhs_q5: &[u8],
        rows: usize,
        cols: usize,
        blocks_per_dot: usize,
        out: &mut [f32],
    ) -> Result<(), QKMatmulError> {
        let mut row = 0usize;
        while row < rows {
            let lhs_base = row * blocks_per_dot;
            let lhs = &lhs_q8[lhs_base..lhs_base + blocks_per_dot];
            let mut col = 0usize;
            while col < cols {
                let rhs_base = col * blocks_per_dot * Q5_0_BLOCK_BYTES;
                let rhs = &rhs_q5[rhs_base..rhs_base + blocks_per_dot * Q5_0_BLOCK_BYTES];
                // SAFETY: The caller proved AVX2/XCR0 once for the whole
                // matmul. Slice bounds follow from the public wrapper's shape
                // validation.
                out[row * cols + col] = unsafe { vec_dot_q5_0_q8_0(rhs, lhs) }?;
                col += 1;
            }
            row += 1;
        }
        Ok(())
    }

    /// SAFETY: Same AVX2/XCR0 precondition as `vec_dot_q4_k_q8_k`.
    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn vec_dot_q6_k_q8_k(
        q6: &[u8],
        q8: &[BlockQ8K],
    ) -> Result<f32, QKMatmulError> {
        if q6.len() != q8.len() * Q6_K_BLOCK_BYTES {
            return Err(QKMatmulError::Length);
        }
        super::vec_dot_q6_k_q8_k(q6, q8)
    }

    /// SAFETY: Same AVX2/XCR0 precondition as `vec_dot_q4_k_q8_k`.
    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn vec_dot_q8_0_q8_0(
        q8_weight: &[u8],
        q8: &[BlockQ8Zero],
    ) -> Result<f32, QKMatmulError> {
        if q8_weight.len() != q8.len() * Q8_0_BLOCK_BYTES {
            return Err(QKMatmulError::Length);
        }

        let mut sum = 0.0f32;
        let mut block_idx = 0usize;
        while block_idx < q8.len() {
            let off = block_idx * Q8_0_BLOCK_BYTES;
            // SAFETY: Same AVX2/XCR0 precondition was required to enter this
            // function and therefore also holds for the per-block helper.
            sum += unsafe {
                vec_dot_block_q8_0_q8_0(&q8_weight[off..off + Q8_0_BLOCK_BYTES], &q8[block_idx])
            }?;
            block_idx += 1;
        }
        Ok(sum)
    }

    /// SAFETY: Same AVX2/XCR0 precondition as `vec_dot_q4_k_q8_k`.
    #[target_feature(enable = "avx2")]
    unsafe fn vec_dot_block_q5_0_q8_0(q5: &[u8], q8: &BlockQ8Zero) -> Result<f32, QKMatmulError> {
        if q5.len() != Q5_0_BLOCK_BYTES {
            return Err(QKMatmulError::Length);
        }

        let d = f16_bits_to_f32(read_u16_le(q5, 0)) * q8.d;
        let qh = read_u32_le(q5, 2);
        let qs = &q5[6..Q5_0_BLOCK_BYTES];
        let mut unpacked = [0i8; Q8_0_VALUES];
        let mut lane = 0usize;
        while lane < 16 {
            let high = ((qh >> lane) & 1) << 4;
            unpacked[lane] = (((qs[lane] & 0x0f) as u32 | high) as i32 - 16) as i8;
            lane += 1;
        }
        lane = 0;
        while lane < 16 {
            let high = ((qh >> (lane + 16)) & 1) << 4;
            unpacked[lane + 16] = (((qs[lane] >> 4) as u32 | high) as i32 - 16) as i8;
            lane += 1;
        }
        // SAFETY: Both arrays contain exactly 32 i8 lanes. AVX2/XCR0 was
        // proven by the caller.
        let dot = unsafe { dot_i8x32(unpacked.as_ptr(), q8.qs.as_ptr()) };
        Ok(d * dot as f32)
    }

    /// SAFETY: Same AVX2/XCR0 precondition as `vec_dot_q4_k_q8_k`.
    #[target_feature(enable = "avx2")]
    unsafe fn vec_dot_block_q8_0_q8_0(
        q8_weight: &[u8],
        q8: &BlockQ8Zero,
    ) -> Result<f32, QKMatmulError> {
        if q8_weight.len() != Q8_0_BLOCK_BYTES {
            return Err(QKMatmulError::Length);
        }

        let d = f16_bits_to_f32(read_u16_le(q8_weight, 0)) * q8.d;
        // SAFETY: The validated block has 32 signed lanes after its 2-byte
        // f16 scale. `q8.qs` has the same length. AVX2/XCR0 was proven.
        let dot = unsafe { dot_i8x32(q8_weight.as_ptr().add(2).cast(), q8.qs.as_ptr()) };
        Ok(d * dot as f32)
    }

    /// SAFETY: The caller must prove AVX2 is available and both pointers name
    /// at least 32 readable i8 lanes.
    #[target_feature(enable = "avx2")]
    unsafe fn dot_i8x32(lhs: *const i8, rhs: *const i8) -> i32 {
        // SAFETY: The caller provides 32 readable lanes for both inputs.
        let lhs_lo = unsafe { _mm_loadu_si128(lhs.cast::<__m128i>()) };
        let rhs_lo = unsafe { _mm_loadu_si128(rhs.cast::<__m128i>()) };
        let lhs_hi = unsafe { _mm_loadu_si128(lhs.add(16).cast::<__m128i>()) };
        let rhs_hi = unsafe { _mm_loadu_si128(rhs.add(16).cast::<__m128i>()) };
        let lhs_lo_wide = _mm256_cvtepi8_epi16(lhs_lo);
        let rhs_lo_wide = _mm256_cvtepi8_epi16(rhs_lo);
        let lhs_hi_wide = _mm256_cvtepi8_epi16(lhs_hi);
        let rhs_hi_wide = _mm256_cvtepi8_epi16(rhs_hi);
        let prod_lo = _mm256_madd_epi16(lhs_lo_wide, rhs_lo_wide);
        let prod_hi = _mm256_madd_epi16(lhs_hi_wide, rhs_hi_wide);
        let accum = _mm256_add_epi32(prod_lo, prod_hi);
        // SAFETY: Same AVX2/XCR0 precondition as this function.
        unsafe { horizontal_sum_i32x8(accum) }
    }

    /// SAFETY: The caller must prove AVX2 is available and that XCR0 enables
    /// XMM/YMM state before entering this target-feature body. The public
    /// selector does that with CPUID + XGETBV and falls back to scalar.
    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn vec_dot_q4_k_q8_k(
        q4: &[u8],
        q8: &[BlockQ8K],
    ) -> Result<f32, QKMatmulError> {
        if q4.len() != q8.len() * Q4_K_BLOCK_BYTES {
            return Err(QKMatmulError::Length);
        }

        let mut sum = 0.0f32;
        let mut block_idx = 0usize;
        while block_idx < q8.len() {
            let off = block_idx * Q4_K_BLOCK_BYTES;
            // SAFETY: Same AVX2/XCR0 precondition was required to enter this
            // function and therefore also holds for the per-block helper.
            sum += unsafe {
                vec_dot_block_q4_k_q8_k(&q4[off..off + Q4_K_BLOCK_BYTES], &q8[block_idx])
            }?;
            block_idx += 1;
        }
        Ok(sum)
    }

    /// SAFETY: Same AVX2/XCR0 precondition as `vec_dot_q4_k_q8_k`.
    #[target_feature(enable = "avx2")]
    unsafe fn vec_dot_block_q4_k_q8_k(q4: &[u8], q8: &BlockQ8K) -> Result<f32, QKMatmulError> {
        if q4.len() != Q4_K_BLOCK_BYTES {
            return Err(QKMatmulError::Length);
        }

        let d = f16_bits_to_f32(read_u16_le(q4, 0)) * q8.d;
        let dmin = f16_bits_to_f32(read_u16_le(q4, 2)) * q8.d;
        let scales = &q4[4..4 + Q4_K_SCALE_BYTES];
        let qs = &q4[4 + Q4_K_SCALE_BYTES..Q4_K_BLOCK_BYTES];

        let low_mask = _mm256_set1_epi8(0x0f);
        let mut accum = _mm256_setzero_si256();
        let mut min_correction = 0i32;
        let mut sub = 0usize;
        while sub < 8 {
            let (scale, min) =
                q4_k::get_scale_min_k4(sub, scales).map_err(|_| QKMatmulError::Q4KScale)?;
            let quant_base = (sub / 2) * 32;
            let q8_base = sub * 32;

            // SAFETY: `quant_base` and `q8_base` select exact 32-byte chunks
            // inside the validated 128-byte Q4_K quant array and 256-byte Q8_K
            // quant array. `loadu` permits unaligned addresses.
            let packed = unsafe { _mm256_loadu_si256(qs.as_ptr().add(quant_base).cast()) };
            let q8_vec = unsafe { _mm256_loadu_si256(q8.qs.as_ptr().add(q8_base).cast()) };
            let q4_vec = if sub.is_multiple_of(2) {
                _mm256_and_si256(packed, low_mask)
            } else {
                let shifted = _mm256_srli_epi16(packed, 4);
                _mm256_and_si256(shifted, low_mask)
            };
            // The q4 lane is unsigned 0..15 and q8 is signed -127..127, so
            // each adjacent-pair maddubs result is within +/-3810 and cannot
            // saturate i16. Scale is 6-bit, so widening to i32 remains bounded.
            let pair_sums = _mm256_maddubs_epi16(q4_vec, q8_vec);
            let scale_vec = _mm256_set1_epi16(scale as i16);
            let scaled = _mm256_madd_epi16(pair_sums, scale_vec);
            accum = _mm256_add_epi32(accum, scaled);

            min_correction += min as i32 * q8_bsums_32(q8, sub);
            sub += 1;
        }

        // SAFETY: Same AVX2/XCR0 precondition as this function.
        let scaled_dot = unsafe { horizontal_sum_i32x8(accum) };
        Ok(d * scaled_dot as f32 - dmin * min_correction as f32)
    }

    /// SAFETY: Same AVX2/XCR0 precondition as `vec_dot_q4_k_q8_k`.
    #[target_feature(enable = "avx2")]
    unsafe fn horizontal_sum_i32x8(value: __m256i) -> i32 {
        let mut lanes = [0i32; 8];
        // SAFETY: `lanes` is a 32-byte local buffer and `storeu` permits
        // unaligned destinations.
        unsafe {
            _mm256_storeu_si256(lanes.as_mut_ptr().cast::<__m256i>(), value);
        }
        let mut sum = 0i32;
        let mut idx = 0usize;
        while idx < lanes.len() {
            sum += lanes[idx];
            idx += 1;
        }
        sum
    }

    /// AVX2-optimized quantization of a single Q8_K block, bit-identical to the
    /// scalar `super::quantize_block_q8_k` oracle.
    ///
    /// Mirrors the scalar exactly: (1) find the signed element with the
    /// largest absolute value — done in scalar to preserve the oracle's
    /// first-wins tie-break (`if abs > amax`, strict `>`, so the lowest index
    /// wins on equal magnitudes; SIMD reductions do not give first-wins); (2)
    /// `iscale = -127.0 / max`; (3) quantize each element with the scalar's
    /// exact magic-number `nearest_int` (`x + 12582912.0`, mask the low 23
    /// bits, re-center by `0x0040_0000`) so IEEE-754 round-to-nearest-even tie
    /// handling is reproduced lane-for-lane — `_mm256_cvtps_epi32` is NOT used
    /// because its rounding can diverge from the magic-number trick at
    /// half-integer ties; (4) clamp to [-127, 127]; (5) compute the 16 group
    /// `bsums`. The degenerate `amax == 0.0` block writes `BlockQ8K::ZERO`
    /// with no division.
    ///
    /// SAFETY: The caller must prove AVX2 is available and XCR0 enables
    /// XMM/YMM state before entering this target-feature body, exactly as the
    /// public selector does via `runtime_available()`.
    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn quantize_block_q8_k(
        input: &[f32],
        out: &mut BlockQ8K,
    ) -> Result<(), QKMatmulError> {
        if input.len() != super::Q8_K_VALUES {
            return Err(QKMatmulError::Length);
        }

        // Phase 1 — signed max-abs selection. Scalar, to preserve the oracle's
        // first-wins tie-break exactly. 256 elements is negligible next to the
        // vectorized quantize + bsums phases below.
        let mut max_val = 0.0f32;
        let mut amax = 0.0f32;
        let mut idx = 0usize;
        while idx < super::Q8_K_VALUES {
            let value = input[idx];
            let abs = value.abs();
            if abs > amax {
                amax = abs;
                max_val = value;
            }
            idx += 1;
        }

        if amax == 0.0 {
            *out = BlockQ8K::ZERO;
            return Ok(());
        }

        let iscale = -127.0f32 / max_val;

        // Phase 2 — vectorized quantize with the scalar's exact magic-number
        // `nearest_int`. `magic = 12582912.0` (= 1.5 * 2^23) biases the float
        // so the rounded integer lands in the low 23 mantissa bits; masking
        // and re-centering extracts it. Per-lane f32 mul/add are IEEE-754
        // round-to-nearest-even, identical to the scalar product + bias, so
        // half-integer ties round the same direction. No FMA: the scalar is a
        // separate mul then add, and `_mm256_fmadd_ps` would fuse and diverge.
        let iscale_vec = _mm256_set1_ps(iscale);
        let magic_vec = _mm256_set1_ps(12_582_912.0f32);
        let mant_mask = _mm256_set1_epi32(0x007f_ffffi32);
        let recenter = _mm256_set1_epi32(0x0040_0000i32);
        let lo_clamp = _mm256_set1_epi32(-127);
        let hi_clamp = _mm256_set1_epi32(127);

        let mut base = 0usize;
        while base < super::Q8_K_VALUES {
            // SAFETY: `base` advances by 8 and stops at Q8_K_VALUES (256), so
            // the 8-element load stays in bounds. `loadu` permits unaligned
            // addresses. AVX2/XCR0 was proven by the caller.
            let in_vec = unsafe { _mm256_loadu_ps(input.as_ptr().add(base)) };
            let prod = _mm256_mul_ps(in_vec, iscale_vec);
            let biased = _mm256_add_ps(prod, magic_vec);
            let bits = _mm256_castps_si256(biased);
            let mant = _mm256_and_si256(bits, mant_mask);
            let quant = _mm256_sub_epi32(mant, recenter);
            let clamped = _mm256_min_epi32(_mm256_max_epi32(quant, lo_clamp), hi_clamp);

            let mut lanes = [0i32; 8];
            // SAFETY: `lanes` is a 32-byte local buffer; `storeu` permits
            // unaligned destinations. AVX2/XCR0 was proven by the caller.
            unsafe { _mm256_storeu_si256(lanes.as_mut_ptr().cast::<__m256i>(), clamped) };
            let mut lane = 0usize;
            while lane < 8 {
                // Values are clamped to [-127, 127], so the truncating `as i8`
                // cast matches the scalar `quant as i8` exactly.
                out.qs[base + lane] = lanes[lane] as i8;
                lane += 1;
            }
            base += 8;
        }

        // Phase 3 — vectorized bsums: 16 groups of 16 signed i8, each summed
        // into an i16. 16 * 127 = 2032, which fits in i16 (max 32767), so no
        // overflow. Reads back the `qs` written in phase 2, matching scalar.
        let mut group = 0usize;
        while group < super::Q8_K_BSUMS {
            let gbase = group * 16;
            // SAFETY: `gbase` advances by 16 and stops at Q8_K_VALUES, so the
            // 16-byte load stays in bounds. AVX2/XCR0 was proven by the caller.
            let narrow = unsafe { _mm_loadu_si128(out.qs.as_ptr().add(gbase).cast::<__m128i>()) };
            let wide = _mm256_cvtepi8_epi16(narrow);
            let mut lanes = [0i16; 16];
            // SAFETY: `lanes` is a 32-byte local buffer; `storeu` permits
            // unaligned destinations. AVX2/XCR0 was proven by the caller.
            unsafe { _mm256_storeu_si256(lanes.as_mut_ptr().cast::<__m256i>(), wide) };
            let mut sum = 0i16;
            let mut lane = 0usize;
            while lane < 16 {
                sum += lanes[lane];
                lane += 1;
            }
            out.bsums[group] = sum;
            group += 1;
        }

        out.d = 1.0f32 / iscale;
        Ok(())
    }

    /// AVX2-optimized dequantization of a single Q4_K block, bit-identical to
    /// the scalar `super::q4_k::dequantize_q4_k` oracle.
    ///
    /// Mirrors the scalar exactly: (1) `d`/`dmin` via `f16_bits_to_f32` (scalar
    /// — once per block, reusing the same function the scalar uses); (2)
    /// `get_scale_min_k4` for the 6-bit `(sc, m)` pairs (**scalar** — 8
    /// indices/block, tiny next to the vectorized dequant); (3) per 64-value
    /// sub-block, `d1 = d * sc1`, `min1 = dmin * m1` (native f32 broadcast),
    /// then vectorize the 32 low-nibble lanes `out = d1 * (qs & 0x0f) - min1`
    /// and the 32 high-nibble lanes `out = d2 * (qs >> 4) - min2`.
    ///
    /// **NO FMA:** the scalar is `d1 * q - min1` = a separate multiply *then*
    /// subtract; `_mm256_fmsub_ps` fuses and diverges — uses `_mm256_mul_ps`
    /// then `_mm256_sub_ps`. Nibble→f32 via `_mm256_cvtepi32_ps` (exact for
    /// 0..15). Lane order preserved (32 low lanes then 32 high lanes per
    /// sub-block, matching the scalar's two inner loops).
    ///
    /// SAFETY: The caller must prove AVX2 is available and XCR0 enables
    /// XMM/YMM state before entering this target-feature body, exactly as the
    /// public selector does via `runtime_available()`.
    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn dequantize_q4_k(
        block: &[u8],
    ) -> Result<[f32; Q4_K_VALUES], QKMatmulError> {
        if block.len() != Q4_K_BLOCK_BYTES {
            return Err(QKMatmulError::Length);
        }

        // Scalar d/dmin — reuse the exact same f16 conversion the oracle uses.
        let d = f16_bits_to_f32(read_u16_le(block, 0));
        let dmin = f16_bits_to_f32(read_u16_le(block, 2));
        let scales = &block[4..4 + Q4_K_SCALE_BYTES];
        let qs = &block[4 + Q4_K_SCALE_BYTES..Q4_K_BLOCK_BYTES];

        let mut out = [0.0f32; Q4_K_VALUES];

        let nibble_mask = _mm256_set1_epi32(0x0f);
        let mut scale_idx = 0usize;
        let mut quant_idx = 0usize;
        let mut out_idx = 0usize;
        while out_idx < Q4_K_VALUES {
            let (sc1, m1) =
                q4_k::get_scale_min_k4(scale_idx, scales).map_err(|_| QKMatmulError::Q4KScale)?;
            let (sc2, m2) = q4_k::get_scale_min_k4(scale_idx + 1, scales)
                .map_err(|_| QKMatmulError::Q4KScale)?;
            let d1 = d * sc1 as f32;
            let min1 = dmin * m1 as f32;
            let d2 = d * sc2 as f32;
            let min2 = dmin * m2 as f32;
            let d1_vec = _mm256_set1_ps(d1);
            let min1_vec = _mm256_set1_ps(min1);
            let d2_vec = _mm256_set1_ps(d2);
            let min2_vec = _mm256_set1_ps(min2);

            // The scalar processes 32 quant bytes per sub-block: 32 low-nibble
            // lanes then 32 high-nibble lanes. We load 32 bytes as two 16-byte
            // halves, widen each to i16x16 → two i32x8, extract nibbles, and
            // write 4×8 low lanes then 4×8 high lanes.
            let mut out_buf = [0f32; 8];
            let mut low_results: [[f32; 8]; 4] = [[0.0; 8]; 4];
            let mut high_results: [[f32; 8]; 4] = [[0.0; 8]; 4];

            let mut half = 0usize;
            while half < 2 {
                // SAFETY: `quant_idx + half*16` stays in bounds (quant_idx
                // advances by 32, qs has 128 bytes). AVX2/XCR0 proven by caller.
                let packed128 = unsafe {
                    _mm_loadu_si128(qs.as_ptr().add(quant_idx + half * 16).cast::<__m128i>())
                };
                let wide16 = _mm256_cvtepi8_epi16(packed128);
                let mut lanes16 = [0i16; 16];
                // SAFETY: 32-byte local buffer; storeu permits unaligned.
                unsafe { _mm256_storeu_si256(lanes16.as_mut_ptr().cast::<__m256i>(), wide16) };
                let lo128 = unsafe { _mm_loadu_si128(lanes16.as_ptr().cast::<__m128i>()) };
                let hi128 = unsafe { _mm_loadu_si128(lanes16.as_ptr().add(8).cast::<__m128i>()) };
                let lo32 = _mm256_cvtepi16_epi32(lo128);
                let hi32 = _mm256_cvtepi16_epi32(hi128);

                let lo_low = _mm256_and_si256(lo32, nibble_mask);
                let lo_high = _mm256_and_si256(_mm256_srli_epi32(lo32, 4), nibble_mask);
                let hi_low = _mm256_and_si256(hi32, nibble_mask);
                let hi_high = _mm256_and_si256(_mm256_srli_epi32(hi32, 4), nibble_mask);

                let group = half * 2;
                let ll = _mm256_cvtepi32_ps(lo_low);
                let lr = _mm256_sub_ps(_mm256_mul_ps(d1_vec, ll), min1_vec);
                // SAFETY: 32-byte local buffer; storeu permits unaligned.
                unsafe { _mm256_storeu_ps(out_buf.as_mut_ptr(), lr) };
                low_results[group] = out_buf;
                let hl = _mm256_cvtepi32_ps(hi_low);
                let hr = _mm256_sub_ps(_mm256_mul_ps(d1_vec, hl), min1_vec);
                // SAFETY: same as above.
                unsafe { _mm256_storeu_ps(out_buf.as_mut_ptr(), hr) };
                low_results[group + 1] = out_buf;
                let lh = _mm256_cvtepi32_ps(lo_high);
                let lhr = _mm256_sub_ps(_mm256_mul_ps(d2_vec, lh), min2_vec);
                // SAFETY: same as above.
                unsafe { _mm256_storeu_ps(out_buf.as_mut_ptr(), lhr) };
                high_results[group] = out_buf;
                let hh = _mm256_cvtepi32_ps(hi_high);
                let hhr = _mm256_sub_ps(_mm256_mul_ps(d2_vec, hh), min2_vec);
                // SAFETY: same as above.
                unsafe { _mm256_storeu_ps(out_buf.as_mut_ptr(), hhr) };
                high_results[group + 1] = out_buf;

                half += 1;
            }

            // Write low-nibble lanes (0..31) then high-nibble lanes (32..63).
            let mut g = 0;
            while g < 4 {
                let mut lane = 0;
                while lane < 8 {
                    out[out_idx + g * 8 + lane] = low_results[g][lane];
                    lane += 1;
                }
                g += 1;
            }
            g = 0;
            while g < 4 {
                let mut lane = 0;
                while lane < 8 {
                    out[out_idx + 32 + g * 8 + lane] = high_results[g][lane];
                    lane += 1;
                }
                g += 1;
            }

            quant_idx += 32;
            scale_idx += 2;
            out_idx += 64;
        }

        Ok(out)
    }
}

fn nearest_int(fval: f32) -> i32 {
    let val = fval + 12_582_912.0f32;
    ((val.to_bits() & 0x007f_ffff) as i32) - 0x0040_0000
}

fn round_away_from_zero(value: f32) -> i32 {
    if value >= 0.0 {
        (value + 0.5) as i32
    } else {
        (value - 0.5) as i32
    }
}

fn read_u16_le(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn f32_to_f16_bits(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let frac = bits & 0x007f_ffff;

    if exp == 0xff {
        if frac == 0 {
            return sign | 0x7c00;
        }
        return sign | 0x7e00;
    }

    let half_exp = exp - 127 + 15;
    if half_exp >= 0x1f {
        return sign | 0x7c00;
    }

    if half_exp <= 0 {
        if half_exp < -10 {
            return sign;
        }
        let mant = frac | 0x0080_0000;
        let shift = (14 - half_exp) as u32;
        let mut half = (mant >> shift) as u16;
        let round_bit = 1u32 << (shift - 1);
        let remainder = mant & (round_bit - 1);
        if mant & round_bit != 0 && (remainder != 0 || half & 1 != 0) {
            half += 1;
        }
        return sign | half;
    }

    let mut half = sign | ((half_exp as u16) << 10) | ((frac >> 13) as u16);
    let round = frac & 0x1fff;
    if round > 0x1000 || (round == 0x1000 && half & 1 != 0) {
        half += 1;
    }
    half
}

fn f16_bits_to_f32(bits: u16) -> f32 {
    let sign = ((bits & 0x8000) as u32) << 16;
    let exp = ((bits & 0x7c00) >> 10) as u32;
    let frac = (bits & 0x03ff) as u32;
    let out = if exp == 0 {
        if frac == 0 {
            sign
        } else {
            let mut mant = frac;
            let mut exp2 = -14i32;
            while mant & 0x0400 == 0 {
                mant <<= 1;
                exp2 -= 1;
            }
            mant &= 0x03ff;
            sign | (((exp2 + 127) as u32) << 23) | (mant << 13)
        }
    } else if exp == 0x1f {
        sign | 0x7f80_0000 | (frac << 13)
    } else {
        sign | ((exp + 112) << 23) | (frac << 13)
    };
    f32::from_bits(out)
}
