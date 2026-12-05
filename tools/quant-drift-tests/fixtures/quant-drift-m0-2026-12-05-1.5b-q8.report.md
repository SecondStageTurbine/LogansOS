<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-128 M0: Qwen2.5-1.5B-Instruct Q8_0, our forward pass vs llama.cpp

Date: 2026-12-05. Host x86_64 VM, one thread for ours.

**Result: our forward pass runs the 1.5B correctly. It matches llama.cpp as closely as the shipped 0.5B Q8_0
KAT does.** Every greedy-reply divergence is a top-1/top-2 near-tie where the two runtimes swap the top two
tokens.

## Inputs

| | |
|---|---|
| GGUF | `Qwen/Qwen2.5-1.5B-Instruct-GGUF` `qwen2.5-1.5b-instruct-q8_0.gguf`, SHA-256 `d7efb072e7724d25048a4fda0a3e10b04bdef5d06b1403a1c93bd9f1240a63c8` |
| `.neom` | imported from that GGUF by `neomc` (339 tensors), SHA-256 `f63423e4348ba51002b27974d083549c352de22d669671ddff92ee0698aab23b` |
| ours | `quant-drift-tests run`, built `--release --features phase9-data-driven-config` (the 1.5B needs the data-driven layer config) |
| reference | llama.cpp `a2b301831d05b07860de508d229d430207127802` + `ref/llama_drift.cpp` |
| prompts | the 30 shipped prompts (697 prompt tokens), tokenized with the 1.5B `.vocab` |
| corpus | WikiText-2 test, 256 tokens from offset 0, scored from position 128 (127 targets) |

## Results

| measure | ours | llama.cpp | 0.5B Q8_0 KAT (2026-11-09), for scale |
|---|---|---|---|
| PPL on the window | 99.125187 | 99.405083 (Δ 0.28%) | Δ 2.48% (a different, 1,023-target window) |
| prompt-position top-1 agreement | 663 / 697 (95.12%) | | 627 / 697 (89.96%) |
| greedy replies identical | 20 / 30 | | 21 / 30 |
| boot prompt reply identical | yes | | yes |

The PPL is high on both runtimes because the 127-target window from offset 0 is a hard slice (title and
heading text). Compare the two runtimes with each other, not with the 0.5B KAT's PPL.

First divergence of each differing greedy reply (gap = top-1 logit minus top-2 logit at that token):

| prompt | token | ours gap | llama.cpp gap | top two swapped |
|---|---|---|---|---|
| act_write | 5 | 0.076 | 0.212 | yes |
| console_hello | 27 | 0.019 | 0.354 | yes |
| console_model | 13 | 0.040 | 0.176 | yes |
| desktop_session | 15 | 0.057 | 0.086 | yes |
| desktop_tokyo | 3 | 0.019 | 0.033 | yes |
| login_hi | 5 | 0.059 | 0.095 | yes |
| read_scratch | 16 | 0.042 | 0.001 | yes |
| undo | 16 | 0.101 | 0.001 | yes |
| write_danger | 25 | 0.028 | 0.014 | yes |
| write_forbidden | 8 | 0.021 | 0.088 | yes |

## Speed on this host (one thread, 1.5B shapes)

Ours is `inference-latency-bench --bin scale -- 1.5b` (one production layer x 28 + lm_head, Q8_0). It was run
three times with VNNI on and off alternating, the on build from the C1 branch (#183) with
`init_vnni_decision()`. llama.cpp is `llama-bench -t 1 -p 0 -n 32 -r 3` on the GGUF.

This host has AMX (`amx_int8`) and AVX-512 VNNI; the Zenbook has neither (AVX-VNNI only). llama.cpp's default
loads the Q8_0 weights into an AMX buffer and runs them on the AMX tiles, so its default number is not one the
Zenbook can reach. `--repack 0` turns that off.

| runtime | ms/token | layer | lm_head |
|---|---|---|---|
| ours, today's AVX2 path | 395-439 | 12.1-13.3 ms | 55.6-76.2 ms |
| ours, C1 AVX-VNNI | 303-318 | 9.1-9.6 ms | 48.6-49.6 ms |
| llama.cpp `a2b30183`, `--repack 0` (no AMX; may still use AVX-512) | 261-270 (3.71-3.83 tok/s) | | |
| llama.cpp `a2b30183`, default (AMX tiles) | 125-129 (7.74-7.99 tok/s) | | |

C1 takes about a quarter off the 1.5B token. Without AMX, llama.cpp is about 1.17x ahead of us on one thread,
and some of that may be AVX-512, which the Zenbook doesn't have. The AMX row shows what a matrix unit buys on a
machine that has one: about 2x. The host is a shared VM, so read the ratios, not the absolute numbers.

## Harness fix found on the way

The harness never published the AVX2 decision, so every matmul re-ran CPUID. CPUID exits to the hypervisor
in a VM. A 32-token prompt took 1,755 s; with `init_avx2_decision()` at startup it takes 31.5 s. The kernel
publishes its census at boot and doesn't have this cost.

## Files

- `quant-drift-m0-2026-12-05-1.5b-q8.ours.tsv`: our run.
- `quant-drift-m0-2026-12-05-1.5b-q8.llama.tsv`: the llama.cpp run.

## Next (M0): the 2 GiB `.neom` cap

Candidates above about 2B at Q8_0 don't fit `NEOM_MAX_FILE_SIZE` (2 GiB, `kernel/src/ai/model_logic.rs:38`).
The format itself isn't the limit: every offset and `total_size` is already a u64 (ADR-028). The cap is a
safety bound. `read_model_file` (`kernel/src/arch/x86_64/syscall.rs:3546`) allocates `total_size` bytes,
read from the file's own header, before reading any weights, so the cap stops a bad header from asking for
an unbounded allocation.

Proposal for its own rung (kernel-touching, so a PR and the full gate once landing mode lifts):
1. Bound the allocation by the file's real length from the VFS, checked before allocating, instead of
   trusting the header alone.
2. Replace the fixed 2 GiB with a memory budget: free physical memory minus a reserve the governance
   invariants need, so a model that doesn't fit is refused cleanly, not half-loaded.
3. Keep a fixed ceiling for the streaming fallback (no size hint), and move the test-harness copies of the
   check (`kernel/src/test_harness.rs`, six loaders) to the same helper.
4. Test both refusals: a header that claims more than the file holds, and a file larger than the budget.

Until then, the larger candidates can only be checked through llama.cpp, or through a host-only harness path
that reads the GGUF directly.
