<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 639: narrow relay-636 A1/A2/Part C re-check (Chad)

**A1's dead-import regression CLOSED; the literal “all ten clippy-clean” claim remains OPEN on one pre-existing lint. A2 CLOSED. Part C's corrected premise, sizing and lease decision CLOSED as a design; implementation and complete decode-memory acceptance remain OPEN. The four existing streamed model tiers have positive reserve/scratch headroom for their intended quantized models. That is not a guarantee against unrelated heap pressure or arbitrary model representations.**

Read the relay-636 dispatch from `origin/main` as requested. Delivery uses relay 639's explicit replacement branch and RETURN path: `codex/m1d-recheck-chad`, `Plans/RETURN-2026-12-06-m1d-recheck-chad.md`. Branch based on `origin/main` at `2d889638e`.

Reviewed **exactly `59d081ecf..7051c25d1`**, one commit, ending at `7051c25d1b7e87dce574b3c7b015ea246412a798`. All source and NOTE citations below refer to that endpoint. The remote branch now also contains `6e99207f6`; its later tier-analysis amendment is **outside this verdict**. No re-review of the other relay-636 findings or M1h.

## A1 — import regression CLOSED; strict ten-scenario claim OPEN

The diff removes exactly eight dead imports from six functions: both `alloc::vec` and `Vec` from `run_accel_sim_forward_equiv` (`kernel/src/test_harness.rs:16265`) and `virtio_accel_load_valid_mlp_model` (`:27669`), and `alloc::vec` from placement (`:16387`), evict (`:16555`), retain (`:16737`) and demote (`:16943`). The retained `Vec` imports still serve those functions. No loader behavior changes.

Executed full kernel Clippy at the pinned endpoint, streaming **off**, individually for all ten harness-loader scenarios:

| `neo-test-` feature suffix | `-D warnings -A dead_code` |
|---|---|
| `accel-sim-forward-equiv` | PASS |
| `accel-placement-residency` | PASS |
| `accel-evict-pressure` | PASS |
| `accel-residency-retain` | PASS |
| `accel-residency-demote` | PASS |
| `accel-model-residency` | PASS |
| `accel-dedup-movement` | **FAIL: pre-existing `clippy::type_complexity`** |
| `accel-residency-daemon` | PASS |
| `virtio-accel-forward-equiv` | PASS |
| `virtio-accel-migrate-roundtrip` | PASS |

Concrete remaining strict-lint failure: `kernel/src/test_harness.rs:18155`, `TARGET: SwitchMutex<Option<([u8; 32], [u8; 8], SlotKey)>>`. This exact declaration is unchanged from `59d081ecf:kernel/src/test_harness.rs:18161`. Re-running that scenario with the additional **explicit** `-A clippy::type_complexity` passes. Thus the newly introduced unused-import errors are closed; reporting ten passes under only the two requested lint flags would be incorrect. This exception is also acknowledged in the reviewed commit message.

## A2 — CLOSED

`kernel/src/mm/heap_policy.rs:115` documents the measured artifact and `:120` now selects `(1792 - 1060) MiB = 732 MiB`. The witness is still **1,111,411,200 bytes** (`tools/heap-policy-logic-tests/src/lib.rs:205`), whose ceiling in MiB is exactly **1060**. The host assertion now pins **732 MiB** (`:50`). The pinned heap-policy host suite passes **12/12**, including all 32 off combinations, on no-growth, source behavior and tier ordering. This closes the former extra 5 MiB deduction; no other budget changes in this commit.

## Part C — corrected design CLOSED, implementation OPEN

**Premise CLOSED.** NOTE r2 (`docs/NOTE-2026-12-06-ot128-m1-working-set.md:12`) now follows the actual consumer: `InventoryDecodeState` owns `Qwen2KvCacheSet` (`kernel/src/ai/qwen_inventory.rs:108`) and constructs it at `:132`. The outer layer vector is infallible (`kernel/src/ai/forward_logic.rs:531`) and each layer allocates heap `Vec<f32>` key/value buffers with `vec!` (`:348`). The `Result` handles shape errors, not allocator exhaustion. Persistent syscall prefill constructs the state at `kernel/src/arch/x86_64/syscall.rs:4658`; it is per generate call, not admission. `GovernedKvCache` is not this consumer. NOTE's syscall citation to `:4623` is stale; `:4658` is the relevant constructor.

**Sizing CLOSED.** Bounds are 2048 prompt tokens and 256 new tokens (`kernel/src/ai/generate_logic.rs:24`, `:27`), and generation passes their checked sum (`kernel/src/arch/x86_64/syscall.rs:4748`). At the largest admitted request, context is 2304. Payload sizing is `2 × layers × kv_heads × head_dim × context × sizeof(f32)`:

- 0.5B: `2 × 24 × 2 × 64 × 2304 × 4 = 56,623,104 bytes = 54 MiB`.
- 7B: `2 × 28 × 4 × 128 × 2304 × 4 = 264,241,152 bytes = 252 MiB`.

The 0.5B shape constants are `kernel/src/ai/forward_logic.rs:28`; the 7B sizing witness is `kernel/src/ai/model_region_logic.rs:583`. At 4096 these become 96 and 448 MiB. These are buffer payloads; layer metadata and allocator overhead also need room. They are exact heap sizes, with no buddy-order rounding.

**Lease decision CLOSED as a design.** NOTE `:30`–`:49` specifies fallible preparation before the weight claim, dropping it on failed load, Model ownership behind a per-model `SwitchMutex<Option<...>>`, take/reset for one decode, return by Drop on success/error/cancellation, `EBUSY` for a leased reserve or oversized context, and unchanged feature-off behavior. This removes the admission-to-use race for the owned KV buffers and leaves FRAME_ALLOC's weight-claim hold bound unchanged. All source routes with a model config are included.

The implementation must make the outer layer metadata allocation fallible too, not only the K/V arrays. The lease must retain a valid owner for its entire lifetime, and return a taken reserve even if constructor work after the take fails. Reset every layer's `used_len`, but preserve the backing allocation's 2304-token stride: `kernel/src/ai/forward_logic.rs:387`, `:418` use that stride, while attention's active length comes from `used_len` (`:413`). A smaller request must not relabel the backing capacity. Drop should return the cache while holding only the per-model lock; do cleanup after releasing it.

Cancellation here is cooperative error return and ordinary local drops, not panic unwinding: `kernel/src/mm/inference_stack.rs:28`–`:37`, `kernel/src/arch/x86_64/syscall.rs:4774`. A Drop-based lease fits that path. There is no promise that aborting the kernel executes Drop.

**Implementation remains OPEN by design.** The reviewed commit adds no reserve to `Model` (`kernel/src/ai/model.rs:55`), no lease/Drop to `InventoryDecodeState` (`kernel/src/ai/qwen_inventory.rs:101`), and no KV preparation before the streamed weight claim (`kernel/src/ai/model_stream.rs:174`). The existing constructor still allocates per call. NOTE `:5` explicitly defers code review, so this is not a claim that r2 falsely reports shipped code. Admission-failure, partial-load rollback, constructor-error return, completion/error/cancellation return, contention, oversized-context refusal, stride reuse, accounting and off/on token-equivalence tests remain requirements for that implementation.

## Streamed heap tiers and remaining decode demand

**Arithmetic fit CLOSED for the four intended M1e quantized tiers; full runtime sufficiency OPEN.** Heap selection is `kernel/src/mm/heap_policy.rs:118`–`:121`, `:146`–`:153`. At context 2304:

| Intended tier | Heap MiB | KV payload MiB | Other retained decode state MiB | Left for scratch and kernel MiB |
|---|---:|---:|---:|---:|
| 0.5B: 24 layers, 2 KV heads, dim 64 | 305 | 54 | 0 | 251 |
| 1.5B: 28, 2, 128 | 732 | 126 | 0 | 606 |
| 3B: 36, 2, 128 | 814 | 162 | 0 | 652 |
| Qwen3.5-0.8B: current 24-layer cache, 2, 256 | 332 | **216** | **19.266 GDN** | **96.734** |

The 1.5B/3B shapes are pinned at `tools/xtask/src/main.rs:25684`, `:25714`; Qwen3.5 at `:25743`. **Do not size today's Qwen3.5 consumer as only six attention layers.** `qwen_inventory.rs:132` constructs KV for all 24 layers before inspecting the schedule at `:139`. Six attention layers alone would be 54 MiB, but that requires a sparse-cache implementation. Additionally, its 18 GDN layers retain 18 MiB recurrent state and 1.265625 MiB convolution state: geometry witness `tools/ai-ops-tests/src/lib.rs:8143`–`:8166`; formulas `kernel/src/ai/ops/gdn.rs:422`, `:430`; heap allocations `kernel/src/ai/qwen_inventory.rs:424`–`:425`.

There is room for the ordinary native-quantized decode buffers in these margins. Quantized matrices stay in their tensor storage (`kernel/src/ai/qwen_inventory.rs:1153`); native matmul allocates the input quantization row and result (`kernel/src/ai/forward_logic.rs:1253`, `:1264`), not an f32 copy of the entire matrix. The existing sizing helper's logits plus 64-row activation allowance, `4*vocab + 64*(2*hidden + 3*ffn)*4` (`kernel/src/ai/model_region_logic.rs:279`), is about **4.580 / 7.892 / 9.642 MiB** for 0.5B/1.5B/3B. These leave about **246.420 / 598.108 / 642.358 MiB** respectively. Qwen3.5's additional per-token GDN vectors are small compared with its remaining 96.734 MiB, and its logits are 0.947 MiB. This is sizing evidence, not a measured peak or an exhaustive allocator bound; the helper is not an admission consumer.

**Remaining design-document gap OPEN:** NOTE `:53`–`:59` correctly excludes logits, activations, prompt/context copies and future batched-prefill buffers, but does not name the **infallible per-call GDN recurrent/conv state** above. A Qwen3.5 request still allocates that state after leasing KV. Include it in the exclusions and generation census. The NOTE's unconditional headroom statement at `:61` does not establish safety under other heap users. Its 6.4 MB load peak is author evidence, not a generation measurement repeated here.

**7B is not a fifth M1e tier.** No 7B selector exists in `heap_policy.rs:128`. Selecting the 0.5B real-brain tier for the 7B shape gives 305 MiB: after 252 MiB KV, only **53 MiB** remains. The helper's 7B logits/64-row allowance is another **16.205 MiB** (`model_region_logic.rs:587`–`:595`), leaving **36.795 MiB** before kernel use and overhead. It is a positive arithmetic margin, not proof that a 7B image is safe. At 4096, 448 MiB KV alone exceeds that heap. A concrete 7B image's heap policy and measured decode high water remain OPEN at this endpoint; no later proposed tier is credited.

KV ownership guarantees owned KV, not every future decode allocation. For example, unquantized output weights take `tensor_to_ops_rhs` (`qwen_inventory.rs:1156`), which holds both the raw f32 matrix and its transposed copy (`:1342`–`:1346`). That demand is not bounded by the small activation/logits formula. Independent heap consumers can also consume the unreserved margins. Reserve or bound these additional resources before promoting “one decode has its KV” to an unconditional “admitted means can decode.”

## Validation and scope

RAG health returned connection refused; used pinned direct reads. No sub-agents. Full kernel command per scenario: `cargo clippy -Zjson-target-spec --offline --no-default-features --features neo-test-<suffix> -- -D warnings -A dead_code`, run from the detached pinned worktree's `kernel/`. Nine passes, one unchanged type-complexity failure; that scenario passes with the explicitly documented additional allowance. Cargo emits profile-package notices; no other compiler lint failure occurred. Host heap-policy tests: 12/12 PASS. Independently computed the staging ceiling and reserve/headroom arithmetic. Logs and scratch files are under `/tmp/chad-relay639`.

Docs-only RETURN. No QEMU, real-model generation census, close-gate run or disk reclaim. No implementation change or later reserve-branch review. Pre-existing untracked workspace content is untouched.
