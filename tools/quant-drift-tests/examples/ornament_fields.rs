// SPDX-License-Identifier: MPL-2.0
//! OT-127, backlog B-10: the three fields the ornament experiment draws from,
//! read out of Arthur's own model with the kernel's own forward pass.
//!
//! `cargo run --release -p quant-drift-tests --example ornament_fields -- <model.neom> <out.bin>`
//!
//! The `.vocab` sidecar must sit beside the `.neom` (as `Model::load` wants).
//! Host only; nothing here ships in an image, and no model bytes are committed.
//!
//! Arthur's model reads text, so nothing here is "what the model sees". The
//! fields are its structure and its state, laid out as grids:
//! - **E**, an embedding slice: the input embedding row of each prompt token
//!   (`token_embd.weight`, one row per token, 896 wide).
//! - **W**, one attention head's weights: the query projection of layer 0,
//!   head 0 (`blk.0.attn_q.weight`, output rows 0..64, 896 wide).
//! - **A**, activations: the residual stream after layer [`LAYER`] at every
//!   position of the prompt (one row per token, 896 wide).
//!
//! Output: `ORNF1`, then for E, W, A in that order `rows: u32`, `cols: u32`
//! and `rows * cols` little-endian f32, row-major.

use std::io::Write;
use std::path::PathBuf;

use quant_drift_tests::model::Model;

/// The fixed prompt, framed as Arthur frames a turn.
pub const PROMPT: &str = "Good morning, Arthur. What is on my desk today?";
/// The layer whose output is field A (of 24).
pub const LAYER: usize = 12;
/// The query head drawn as field W.
pub const HEAD: usize = 0;

fn main() {
    let mut args = std::env::args().skip(1);
    let neom = PathBuf::from(args.next().expect("usage: <model.neom> <out.bin>"));
    let out = PathBuf::from(args.next().expect("usage: <model.neom> <out.bin>"));
    let (model, vocab) = Model::load(&neom).expect("load the .neom");
    let cfg = model.config;
    let hidden = cfg.hidden_size;
    let tokens = model
        .frame_prompt(&vocab, PROMPT)
        .expect("frame the prompt");
    let positions: Vec<usize> = (0..tokens.len()).collect();
    let states = model.hidden_per_layer_at_positions(&tokens, &positions);

    let mut e = Vec::with_capacity(tokens.len() * hidden);
    let mut a = Vec::with_capacity(tokens.len() * hidden);
    for (_, layers) in &states {
        e.extend_from_slice(&layers[0]);
        a.extend_from_slice(&layers[LAYER + 1]);
    }

    let q = model.tensor_f32("blk.0.attn_q.weight", cfg.attn_q_projection_size, hidden);
    let head_dim = cfg.attn_q_projection_size / cfg.q_heads;
    let w = q[HEAD * head_dim * hidden..(HEAD + 1) * head_dim * hidden].to_vec();

    let mut f = std::fs::File::create(&out).expect("create the output");
    f.write_all(b"ORNF1").unwrap();
    for (rows, data) in [(tokens.len(), &e), (head_dim, &w), (tokens.len(), &a)] {
        f.write_all(&(rows as u32).to_le_bytes()).unwrap();
        f.write_all(&(hidden as u32).to_le_bytes()).unwrap();
        for v in data.iter() {
            f.write_all(&v.to_le_bytes()).unwrap();
        }
    }
    println!(
        "prompt {PROMPT:?}: {} tokens; E {}x{hidden}, W (layer 0 head {HEAD}) {head_dim}x{hidden}, A (after layer {LAYER}) {}x{hidden}",
        tokens.len(),
        tokens.len(),
        tokens.len()
    );
}
