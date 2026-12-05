// SPDX-License-Identifier: MPL-2.0
//! The per-token decode step and the prefill driver, kernel-free.
//!
//! `qwen_inventory::InventoryDecodeState` advances through exactly this code;
//! the host crate `tools/ai-ops-tests` mounts the same file and drives it with
//! the real `forward_logic` layers at Qwen2.5-0.5B shapes. So the prefill
//! lm_head skip (Arthur latency NOTE, fix 3) is proven on the code that ships:
//! a step that skipped a layer, a cache write or the position bump when it skips
//! the logits fails the host KAT (review item 18).
//!
//! The kernel's adapter ([`TokenForward`]) is the embedding + layer loop and
//! the norm + lm_head, the same two calls on every path; nothing about whether
//! logits are wanted reaches it.

extern crate alloc;

use alloc::vec::Vec;

/// One token's forward, split where the prefill skip cuts it.
pub trait TokenForward {
    type Error;
    /// Embed `token` and run every layer at `position`, writing each layer's
    /// K/V (and recurrent) state. Returns the final hidden state.
    fn layers(&mut self, token: u32, position: usize) -> Result<Vec<f32>, Self::Error>;
    /// The output projection of a final hidden state: norm + lm_head.
    fn output(&mut self, hidden: &[f32]) -> Result<Vec<f32>, Self::Error>;
    /// OT-128 C2: embed `tokens` and run them through every layer as one batch
    /// at positions `start..start + tokens.len()`, writing each layer's K/V for
    /// every position. Returns the LAST token's final hidden state, which must
    /// equal what `layers` returns for it after the earlier tokens one at a
    /// time. `Ok(None)` means this forward cannot batch (a recurrent layer, or
    /// the feature off) and nothing was changed; the caller then uses `layers`.
    fn layers_batch(
        &mut self,
        _tokens: &[u32],
        _start: usize,
    ) -> Result<Option<Vec<f32>>, Self::Error> {
        Ok(None)
    }
}

/// OT-128 C2: prompt tokens per batched chunk. Bounds the activation buffers
/// (rows x FFN width) while one weight load still serves many tokens.
pub const PREFILL_CHUNK: usize = 64;

/// Where the decode is: the next position, and the context bound.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecodeCursor {
    position: usize,
    max_context: usize,
}

impl DecodeCursor {
    pub const fn new(max_context: usize) -> Self {
        Self {
            position: 0,
            max_context,
        }
    }

    /// Positions consumed so far (tokens processed).
    pub const fn position(&self) -> usize {
        self.position
    }

    /// One token: the layer stack always, the output projection only when
    /// `want_logits`, then the next position. Past the context bound it fails
    /// with `full` and changes nothing.
    pub fn step<F: TokenForward>(
        &mut self,
        forward: &mut F,
        token: u32,
        want_logits: bool,
        full: F::Error,
    ) -> Result<Option<Vec<f32>>, F::Error> {
        if self.position >= self.max_context {
            return Err(full);
        }
        self.step_unchecked(forward, token, want_logits)
    }

    /// OT-128 C2: the prompt through the layer stack in chunks of at most
    /// `chunk` tokens ([`TokenForward::layers_batch`]), then the output
    /// projection of the last token only. The result and every layer's state
    /// equal [`prefill_last_logits`] over [`Self::step`]: the last token's
    /// logits, or an empty vector for an empty prompt. A forward that cannot
    /// batch, or a prompt that does not fit the context bound, takes that
    /// token-at-a-time path itself, so the errors and the partial state on a
    /// full context are the same as before.
    pub fn prefill<F: TokenForward>(
        &mut self,
        forward: &mut F,
        prompt: &[u32],
        chunk: usize,
        full: F::Error,
    ) -> Result<Vec<f32>, F::Error> {
        let fits = self
            .position
            .checked_add(prompt.len())
            .is_some_and(|end| end <= self.max_context);
        if prompt.is_empty() || chunk == 0 || !fits {
            return self.prefill_one_at_a_time(forward, prompt, full);
        }
        let mut hidden = Vec::new();
        let mut done = 0usize;
        while done < prompt.len() {
            let end = prompt.len().min(done + chunk);
            match forward.layers_batch(&prompt[done..end], self.position)? {
                Some(last) => {
                    hidden = last;
                    self.position += end - done;
                    done = end;
                }
                None => {
                    return self.prefill_one_at_a_time(forward, &prompt[done..], full);
                }
            }
        }
        forward.output(&hidden)
    }

    fn prefill_one_at_a_time<F: TokenForward>(
        &mut self,
        forward: &mut F,
        prompt: &[u32],
        full: F::Error,
    ) -> Result<Vec<f32>, F::Error> {
        // `prefill_last_logits` over `step`, written out so `full` can move
        // into the one error it becomes.
        let mut logits = Vec::new();
        for (idx, &token) in prompt.iter().enumerate() {
            if self.position >= self.max_context {
                return Err(full);
            }
            if let Some(out) = self.step_unchecked(forward, token, idx + 1 == prompt.len())? {
                logits = out;
            }
        }
        Ok(logits)
    }

    /// [`Self::step`] after its context-bound check.
    fn step_unchecked<F: TokenForward>(
        &mut self,
        forward: &mut F,
        token: u32,
        want_logits: bool,
    ) -> Result<Option<Vec<f32>>, F::Error> {
        let hidden = forward.layers(token, self.position)?;
        let logits = if want_logits {
            Some(forward.output(&hidden)?)
        } else {
            None
        };
        self.position += 1;
        Ok(logits)
    }
}

/// Drive a prompt through `step(token, want_logits)`, asking for logits only on
/// the last token. Every token advances the state identically; the earlier ones
/// skip the output projection, whose result prefill never used. Returns the
/// last token's logits, or an empty vector for an empty prompt (what the
/// per-token loop returned).
pub fn prefill_last_logits<E>(
    prompt: &[u32],
    mut step: impl FnMut(u32, bool) -> Result<Option<Vec<f32>>, E>,
) -> Result<Vec<f32>, E> {
    let mut logits = Vec::new();
    for (idx, &token) in prompt.iter().enumerate() {
        let last = idx + 1 == prompt.len();
        if let Some(out) = step(token, last)? {
            logits = out;
        }
    }
    Ok(logits)
}
