// SPDX-License-Identifier: MPL-2.0
// How much compute headroom a batched (GEMM) prefill has over today's
// token-at-a-time prefill, on this host. OT-128 THINK
// (docs/THINK-2026-12-04-arthur-on-the-gpu.md), part 1.
//
// 1. The production Q8_0 x Q8_0 matmul (`matmul_q8_0_q8_0_with_kernel`, AutoAvx2)
//    on a DRAM-resident 7B FFN matrix (18944 x 3584), with 1 and 8 activation rows.
//    Today's loop is row-outer, so 8 rows stream the weights 8 times.
// 2. The same production dot, called column-outer: each weight row is loaded once
//    and dotted against all 8 activation rows while it is in L1. Same dot, same
//    bytes out; only the loop order changes.
// 3. The AVX-VNNI (vpdpbusd, 256-bit) peak int8 multiply-accumulate rate of one core.
//
//   cargo run --release --features phase9-avx2-matmul,phase9-quantized-matmul,phase9-real-quant \
//       --bin prefill_ceiling
#![allow(dead_code, unused_imports, unexpected_cfgs)]
extern crate alloc;
#[path = "../../../../kernel/src/ai/tensor_logic.rs"] mod tensor_logic;
#[path = "../../../../kernel/src/ai/ops/mod.rs"]
mod ops;
use ops::qk_matmul::*;
use std::time::Instant;

fn rnd(n: usize, s: &mut u64) -> Vec<u8> {
    (0..n).map(|_| { *s ^= *s << 13; *s ^= *s >> 7; *s ^= *s << 17; *s as u8 }).collect()
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,avxvnni")]
unsafe fn vnni_peak(iters: u64) -> i32 {
    use std::arch::x86_64::*;
    let a = _mm256_set1_epi8(3);
    let b = _mm256_set1_epi8(5);
    let (mut c0, mut c1, mut c2, mut c3) = (_mm256_setzero_si256(), _mm256_setzero_si256(), _mm256_setzero_si256(), _mm256_setzero_si256());
    let (mut c4, mut c5, mut c6, mut c7) = (_mm256_setzero_si256(), _mm256_setzero_si256(), _mm256_setzero_si256(), _mm256_setzero_si256());
    for _ in 0..iters {
        c0 = _mm256_dpbusd_avx_epi32(c0, a, b); c1 = _mm256_dpbusd_avx_epi32(c1, a, b);
        c2 = _mm256_dpbusd_avx_epi32(c2, a, b); c3 = _mm256_dpbusd_avx_epi32(c3, a, b);
        c4 = _mm256_dpbusd_avx_epi32(c4, a, b); c5 = _mm256_dpbusd_avx_epi32(c5, a, b);
        c6 = _mm256_dpbusd_avx_epi32(c6, a, b); c7 = _mm256_dpbusd_avx_epi32(c7, a, b);
    }
    let s = _mm256_add_epi32(_mm256_add_epi32(_mm256_add_epi32(c0, c1), _mm256_add_epi32(c2, c3)),
        _mm256_add_epi32(_mm256_add_epi32(c4, c5), _mm256_add_epi32(c6, c7)));
    _mm256_extract_epi32(s, 0)
}

fn main() {
    init_avx2_decision();
    let (cols, shared) = (18944usize, 3584usize); // a 7B FFN gate/up matrix
    let bpd = shared / 32;
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    let mut w = rnd(cols * bpd * 34, &mut s);
    for b in w.chunks_mut(34) { b[0] = 0; b[1] = 0x20; }
    let x: Vec<f32> = (0..8 * shared).map(|i| ((i % 29) as f32 - 14.0) * 0.01).collect();
    let mut act = vec![BlockQ8Zero { d: 0.0, qs: [0; 32] }; 8 * bpd];
    for r in 0..8 { quantize_row_q8_0(&x[r * shared..(r + 1) * shared], &mut act[r * bpd..(r + 1) * bpd]).unwrap(); }
    let mb = w.len() as f64 / 1e6;
    let ops_per_row = 2.0 * cols as f64 * shared as f64;
    let mut out = vec![0f32; 8 * cols];
    let time = |f: &mut dyn FnMut()| { f(); let t = Instant::now(); for _ in 0..3 { f(); } t.elapsed().as_secs_f64() / 3.0 };
    let t1 = time(&mut || matmul_q8_0_q8_0_with_kernel(&act[..bpd], &w, 1, cols, shared, &mut out[..cols], QKMatmulKernel::AutoAvx2).unwrap());
    let t8 = time(&mut || matmul_q8_0_q8_0_with_kernel(&act, &w, 8, cols, shared, &mut out, QKMatmulKernel::AutoAvx2).unwrap());
    let mut out_co = vec![0f32; 8 * cols];
    let tco = time(&mut || {
        for c in 0..cols {
            let rhs = &w[c * bpd * 34..(c + 1) * bpd * 34];
            for r in 0..8 {
                out_co[r * cols + c] = vec_dot_q8_0_q8_0_with_kernel(rhs, &act[r * bpd..(r + 1) * bpd], QKMatmulKernel::AutoAvx2).unwrap();
            }
        }
    });
    let same = out.iter().zip(&out_co).all(|(a, b)| a.to_bits() == b.to_bits());
    println!("7B FFN matrix {cols}x{shared} Q8_0 ({mb:.0} MB), one thread, production AVX2 dot:");
    println!("  1 row  (decode):              {:.1} ms  {:.1} GB/s  {:.1} GOP/s", t1 * 1e3, mb / 1e3 / t1, ops_per_row / t1 / 1e9);
    println!("  8 rows row-outer (today):     {:.1} ms  = {:.2}x one row  {:.1} GOP/s", t8 * 1e3, t8 / t1, 8.0 * ops_per_row / t8 / 1e9);
    println!("  8 rows column-outer (reorder): {:.1} ms  = {:.2}x one row  {:.1} GOP/s  bytes identical to row-outer: {same}",
        tco * 1e3, tco / t1, 8.0 * ops_per_row / tco / 1e9);
    if std::is_x86_feature_detected!("avxvnni") {
        let iters = 200_000_000u64;
        let t = Instant::now();
        let r = unsafe { vnni_peak(iters) };
        let dt = t.elapsed().as_secs_f64();
        std::hint::black_box(r);
        // 8 vpdpbusd per iter, each 32 u8*s8 multiply-adds = 64 ops.
        println!("AVX-VNNI peak, one core: {:.0} GOP/s int8", iters as f64 * 8.0 * 64.0 / dt / 1e9);
    } else {
        println!("AVX-VNNI not present on this host");
    }
}
