// SPDX-License-Identifier: MPL-2.0
// Host timing of one production Qwen2 layer + lm_head (forward_logic.rs) with
// every matrix in Q8_0 (Arthur's shipped quantization), at the shapes of
// Qwen2.5-0.5B, 1.5B, 3B and 7B. Synthetic weights: timing is value-independent.
// Also measures this host's single-thread and all-thread streaming read
// bandwidth, so the matvec's effective bandwidth can be compared with the
// memory floor. OT-128 THINK (docs/THINK-2026-12-04-arthur-on-the-gpu.md).
//
//   cargo run --release --features phase9-avx2-matmul,phase9-quantized-matmul,phase9-real-quant \
//       --bin scale -- [0.5b|1.5b|3b|7b|all]
#![allow(dead_code, unused_imports, unexpected_cfgs)]
extern crate alloc;
#[path = "../../../../kernel/src/ai/tensor_logic.rs"] mod tensor_logic;
#[path = "../../../../kernel/src/ai/ops/mod.rs"]
mod ops;
#[path = "../../../../kernel/src/ai/gguf_logic.rs"] mod gguf_logic;
#[path = "../../../../kernel/src/ai/kv_layout.rs"] mod kv_layout;
#[path = "../../../../kernel/src/ai/model_logic.rs"] mod model_logic;
#[path = "../../../../kernel/src/ai/forward_logic.rs"] mod forward_logic;
use forward_logic::*;
use std::time::Instant;

/// (name, hidden, ffn, q_heads, kv_heads, head_dim, layers, vocab) from each
/// model's upstream `config.json` (Qwen2.5 family).
const SHAPES: &[(&str, usize, usize, usize, usize, usize, usize, usize)] = &[
    ("0.5b", 896, 4864, 14, 2, 64, 24, 151936),
    ("1.5b", 1536, 8960, 12, 2, 128, 28, 151936),
    ("3b", 2048, 11008, 16, 2, 128, 36, 151936),
    ("7b", 3584, 18944, 28, 4, 128, 28, 152064),
];

fn rnd(n: usize, s: &mut u64) -> Vec<u8> {
    (0..n).map(|_| { *s ^= *s << 13; *s ^= *s >> 7; *s ^= *s << 17; *s as u8 }).collect()
}
/// A Q8_0 matrix of `rows` rows of `shared` values: 34-byte blocks of 32
/// values, f16 scale kept small so nothing saturates.
fn q8(shared: usize, rows: usize, s: &mut u64) -> Vec<u8> {
    let mut w = rnd(rows * shared / 32 * 34, s);
    for b in w.chunks_mut(34) { b[0] = 0; b[1] = 0x20; }
    w
}

fn bandwidth_gbs(threads: usize) -> f64 {
    let per = 256usize << 20; // 256 MiB per thread, far beyond any cache
    let bufs: Vec<Vec<u64>> = (0..threads).map(|i| vec![i as u64 + 1; per / 8]).collect();
    let mut best = 0.0f64;
    for _ in 0..3 {
        let t = Instant::now();
        std::thread::scope(|sc| {
            for b in &bufs {
                sc.spawn(move || {
                    let mut acc = 0u64;
                    for c in b.chunks(8) { acc = acc.wrapping_add(c[0] ^ c[3] ^ c[7]); }
                    std::hint::black_box(acc);
                });
            }
        });
        let gbs = (per * threads) as f64 / t.elapsed().as_secs_f64() / 1e9;
        best = best.max(gbs);
    }
    best
}

fn main() {
    ops::qk_matmul::init_avx2_decision();
    let which = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    println!("host stream read: 1 thread {:.1} GB/s, {} threads {:.1} GB/s",
        bandwidth_gbs(1), threads, bandwidth_gbs(threads));
    let pos: usize = std::env::var("POS").ok().and_then(|v| v.parse().ok()).unwrap_or(32);
    for &(name, h, ff, qh, kvh, hd, layers, vocab) in SHAPES {
        if which != "all" && which != name { continue; }
        let mut c = Qwen2LayerConfig::qwen25_05b();
        c.hidden_size = h; c.intermediate_size = ff; c.q_heads = qh; c.kv_heads = kvh; c.head_dim = hd;
        c.rope_dimension_count = hd; c.attn_q_projection_size = qh * hd;
        let kv = kvh * hd;
        let mut s = 0x1234_5678_9abc_def0u64;
        let dts = Qwen2LayerDtypes { attn_q: TensorDtype::Q8_0, attn_k: TensorDtype::Q8_0, attn_v: TensorDtype::Q8_0,
            attn_o: TensorDtype::Q8_0, ffn_gate: TensorDtype::Q8_0, ffn_up: TensorDtype::Q8_0, ffn_down: TensorDtype::Q8_0 };
        let wq = q8(h, h, &mut s); let wk = q8(h, kv, &mut s); let wv = q8(h, kv, &mut s);
        let wo = q8(h, h, &mut s); let wg = q8(h, ff, &mut s); let wu = q8(h, ff, &mut s);
        let wd = q8(ff, h, &mut s); let wlm = q8(h, vocab, &mut s);
        let layer_bytes = wq.len() + wk.len() + wv.len() + wo.len() + wg.len() + wu.len() + wd.len();
        let norm = vec![1.0f32; h]; let bq = vec![0.01f32; h]; let bkv = vec![0.01f32; kv];
        let weights = Qwen2LayerWeights { attn_norm: &norm, attn_q: &[], attn_k: &[], attn_v: &[],
            attn_q_bias: Some(&bq), attn_k_bias: Some(&bkv), attn_v_bias: Some(&bkv), attn_o: &[], ffn_norm: &norm,
            ffn_gate: &[], ffn_up: &[], ffn_down: &[], dtypes: dts,
            quantized: Qwen2QuantizedLayerWeights { attn_q: Some(&wq), attn_k: Some(&wk), attn_v: Some(&wv), attn_o: Some(&wo),
                ffn_gate: Some(&wg), ffn_up: Some(&wu), ffn_down: Some(&wd) } };
        let mut cache = Qwen2KvCacheLayer::new(c, pos.max(64)).unwrap();
        let x: Vec<f32> = (0..h).map(|i| ((i % 13) as f32 - 6.0) * 0.05).collect();
        let n = QwenAttentionNormWeights::NONE;
        let t = Instant::now();
        for p in 0..pos {
            std::hint::black_box(forward_layer_with_gqa_attention_with_norms(&x, weights, c, p as u64, true, Some(&mut cache), None, n).unwrap());
        }
        let layer = t.elapsed().as_secs_f64() / pos as f64;
        let reps = 5;
        let t = Instant::now();
        for _ in 0..reps { std::hint::black_box(swiglu_ffn(&x, weights, c).unwrap()); }
        let ffn = t.elapsed().as_secs_f64() / reps as f64;
        let t = Instant::now();
        let logits = qwen2_output_logits(&x, Qwen2OutputWeights { output_norm: &norm, output: &[], output_dtype: TensorDtype::Q8_0,
            output_quantized: Some(&wlm), output_bias: None }, c, vocab).unwrap();
        let lm = t.elapsed().as_secs_f64();
        std::hint::black_box(&logits);
        let token = layer * layers as f64 + lm;
        let total_bytes = layer_bytes * layers + wlm.len();
        println!("{name}: Q8_0 weights read per token {:.2} GB | layer {:.2} ms (ffn {:.2}) x {layers} + lm_head {:.1} ms \
                  => {:.0} ms/token single-thread, effective {:.1} GB/s",
            total_bytes as f64 / 1e9, layer * 1e3, ffn * 1e3, lm * 1e3, token * 1e3, total_bytes as f64 / token / 1e9);
    }
}
