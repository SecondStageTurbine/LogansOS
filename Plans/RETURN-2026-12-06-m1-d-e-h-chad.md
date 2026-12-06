<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 636: OT-128 M1d/M1e/M1h and working-set design (Chad)

**Verdict: cap routing, heap kill-switch, rebased fixes, order gate and M1h PASS. The exact 1.5B staging subtraction and harness lint cleanliness have narrow OPEN findings. The working-set NOTE's claim about the inventory decode path FAILS: that path allocates its KV on the heap, infallibly, per generate call. Working-set admission remains OPEN. Choose reservation/ownership (A), after correcting that premise and implementing the consumer.**

Delivery follows `Plans/DISPATCH-2026-12-06-relay-636-m1d-m1e-m1h-workingset.md` fetched from
`origin/main` at `a659f842d87dedbf621838d32886ebd3ee8b1b9d`. Reviewed Part A and C at
`59d081ecf765e5a4a43964e4ae25604a279f8eaf`, against `7ca4e0b16e9c740691169d2b6d6dee44a853e488`;
Part B at `07f0efcc98b39e76d84479c142ac5a749276c574`, against its parent. Unless marked **M1h**,
all code and NOTE citations below refer to **59d081ecf**, not the files on this RETURN branch.
Read the relay-614, 622 and 632 RETURNs. Their closed F1/F2 findings are not reopened here.

## Part A — M1d and M1e

| Dispatch item | Result and evidence |
|---|---|
| 1. One model-format cap | **PASS.** `kernel/src/ai/model_logic.rs:38`, `:368`, `:374` define 2 GiB off / 64 GiB on. The kernel wrapper at `kernel/src/ai/model.rs:611` supplies the feature value. `Model::from_neom_bytes` uses `validate_neom_capped` at `:102`; the size hint uses it at `kernel/src/arch/x86_64/syscall.rs:3610`; accumulated whole-file reads use it at `:3648`; the streamed loader uses it at `kernel/src/ai/model_stream.rs:99`, passing it to both header and table validation. `kernel/src/ai/model_logic.rs:1172` enforces the snapshot length and cap. The nine harness readers now use `harness_read_model`, whose check is at `kernel/src/test_harness.rs:15668`. All 18 old read/too-large failure strings survive unchanged. No independent literal model-loader size check remains. Legacy host-facing `validate_neom` / `neom_total_size_hint` wrappers deliberately retain the off cap (`model_logic.rs:362`, `:1104`); no kernel caller still uses them. |
| 1. Boundary and fallback staging | **PASS.** Executed `tools/model-logic-tests/src/lib.rs:46`: 2 GiB + 4096 is refused off and accepted on by the size hint; exactly 2 GiB is accepted off. This is a size-check witness, not a complete multi-GiB model load. Whole-file fallback staging uses `try_reserve_exact` on the hint path and `try_reserve` on accumulated reads with streaming on (`kernel/src/arch/x86_64/syscall.rs:3621`, `:3652`); allocation failure returns ENOMEM before `resize` / `extend_from_slice`. Off retains the old allocation behavior. The harness helper still grows infallibly (`test_harness.rs:15671`), as its old loops did; it is not a new fallible large-model harness path. |
| 2. Off equality, on budgets, default and order | **PASS for selection and documented budgets; FAIL narrowly on the exact 1.5B model subtraction, A2 below.** `kernel/src/mm/heap_policy.rs:135` delegates to the old source policy and returns it immediately off (`:142`). Executed all 32 source/flag combinations off and the all-32 no-growth check on (`tools/heap-policy-logic-tests/src/lib.rs:31`, `:74`). On selects 305 / 332 / 727 / 814 MiB; default remains 4 MiB. The const assertion at that test file's `:84` enforces strict tier order when the test crate compiles. Kernel wiring is `kernel/src/mm/heap.rs:62`; the existing installer/scenario heap floor at `:39` is unchanged. |
| 3. Rebased fixes | **PASS, unchanged patches.** Stable patch IDs match: `dd875b695` = `ce11e23d3` = `6596533f660f8f0eef40f40637367bb6423b4f11`; `ea230104` = `c03918c25` = `68f15628197351e3e3ba0f24507f27dfa448d140`. Final byte-count logging is `kernel/src/neofs_model.rs:116`; final legacy-order allocation and separate ceiling check are `kernel/src/test_harness.rs:47209`, `:47237`. The later diagnostic change is covered separately below. |
| 4. Ceiling diagnostic and needle | **PASS.** `kernel/src/test_harness.rs:47227` prints `max_order=<MAX_ORDER> alloc_order=<order>`; the cell allocates legacy order 16 and separately requires ceiling 18 on / 16 off (`:47210`, `:47237`). `tools/xtask/src/main.rs:25659` selects the complete needle `real_lm max_order=18 alloc_order=16 ` only when `extra_features_include` finds the exact token. Its comma/space/tab parser is at `:10609`, matching extra-feature build parsing at `:9384`. `require_serial_contains` at `:26663` requires that full substring. Host probes pass off and on; forcing MAX_ORDER to 16 with streaming on fails the cell and does not match the on needle. A similarly named `model-stream-load-control` token does not select 18. |
| 5. Feature-off equivalence | **PASS for load decisions, cap, heap budget and allocation route; not byte-for-byte equivalence.** The new capped validator calls the same underlying function with the same 2 GiB cap, the heap policy returns the prior budget, and the new staging reserves are cfg-gated. Harness read/too-large reasons remain identical. The real-LM test diagnostic gains `alloc_order=16` even off, and xtask now requires it (`test_harness.rs:47227`; `tools/xtask/src/main.rs:25662`). There are also new unused-import warnings in affected scenario builds, A1 below. With M1h additionally applied, its NeoFS scenario cache evicts even with model streaming off; that is its intentional, independently scoped change. |

Harness helper call sites: `kernel/src/test_harness.rs:16309`, `:16425`, `:16604`, `:16785`, `:16988`,
`:17830`, `:18239`, `:21811`, `:27694`. A diff-based multiset comparison confirms preservation of all
nine pairs of failure reasons, including each scenario's own prefix.

Cap scope: NeoFS itself retains its independent filesystem file-size limit at
`kernel/src/fs/neofs/format.rs:22`, enforced by inode decoding at `:206`. This is not another `.neom`
loader check, and these commits do not make a >2 GiB file storable/readable on NeoFS. The cap boundary
test alone must not be taken as that end-to-end acceptance.

### A1 — OPEN: helper extraction leaves unused imports, including with streaming off

`kernel/src/test_harness.rs:27676` and `:27677` retain `use alloc::vec` and `use alloc::vec::Vec` in
`virtio_accel_load_valid_mlp_model`; neither is used after the read loop moves into the helper.
The same pair is unused in `run_accel_sim_forward_equiv` at `:16267` / `:16268`. Several other
converted functions retain an unused `alloc::vec` import as well, for example `:16392`.

Concrete configurations: `neo-test-virtio-accel-forward-equiv` or
`neo-test-virtio-accel-migrate-roundtrip`, with `model-stream-load` **off**. These compile the helper
and emit the two new unused-import warnings. Under `-D warnings -A dead_code`, the repository's lint
policy (`.github/workflows/ci.yml:1597`), they are errors; allowing dead code does not allow unused
imports. The current matrix does not list these two scenarios, so this is not a claim that its
existing entries fail.

Reproduced with the exact extracted helper and minimal collaborators using
`rustc --edition=2024 --crate-type=lib --emit=metadata -D unused-imports`: exit 1, both unused imports
reported. This is an extraction probe, not a full kernel clippy execution. Remove imports made
obsolete by the extraction; keep those still used elsewhere in each function.

### A2 — OPEN: the 1.5B tier removes 5 MiB more than the recorded model rounded to MiB

`kernel/src/mm/heap_policy.rs:115`, `:119` subtract **1065 MiB** from 1792 MiB to produce 727 MiB.
But the existing measured-model witness at `tools/heap-policy-logic-tests/src/lib.rs:205` is
**1,111,411,200 bytes**, also the expected size in the 1.5B boot oracle
(`tools/xtask/src/main.rs:25683`). That is 1059.92431640625 MiB, rounding up to **1060 MiB**.

Concrete input: `heap_size_bytes_for_load(true, false, true, true, false, false)` returns 727 MiB;
the off value is 1792 MiB. Removing the measured staging buffer rounded up by the same rule as
the other tiers would leave **732 MiB**. The shipped test merely pins 727 and cannot detect a wrong
staging-size estimate. The 0.5B / Qwen3.5 / 3B deductions of 639 / 692 / 2002 MiB do match their
recorded model sizes rounded up.

This is a narrow failure of dispatch item 2's **exact staging subtraction** statement, not evidence
that 727 MiB is insufficient. Reconcile the 1065 MiB estimate with the measured artifact or state
and justify the extra 5 MiB headroom reduction. For the boot-module 0.5B source, 305 MiB is already
the old budget (`heap_policy.rs:101`), so streaming removes zero additional staging there; it does
not subtract 639 MiB twice.

## Part B — M1h

**6. PASS.** At **M1h**, `kernel/Cargo.toml:1761` adds only `neofs-cache-evict` to
`neo-test-arthur-neofs-model`; its derived normal, damaged, module-wins and off scenarios inherit it
at `:1762`–`:1765`. The product already enables that feature at `:174`.
`kernel/src/fs/neofs/cache.rs:47` selects 256 cached blocks with the feature and no capacity without
it. Thus a read-only model-hash verification no longer retains the whole model in this scenario's
cache. Product also has `neofs-cache-index`; M1h aligns the eviction policy, not every product feature.

The commit changes **only kernel/Cargo.toml**: fixture bytes, construction, pins, kernel assertions,
and xtask's positive and negative oracles are identical to its parent. In particular, the source,
ready-state and pin witnesses remain at **M1h** `tools/xtask/src/main.rs:30765`; damaged refusal at
`:30790`; boot-module precedence at `:30810`; kill-switch absence at `:30831`; present/absent
enforcement at `:30847` / `:30859`. Nothing is weakened. The commit message explicitly explains the
669,799,936-byte verification caching/OOM and the former tiny-fixture configuration mismatch.
Its claimed fixture and real-model runs are author evidence, not runs repeated in this review.

## Part C — working-set design

### 7. FAIL: the NOTE follows the wrong cache implementation

`docs/NOTE-2026-12-06-ot128-m1-working-set.md:16` describes `GovernedKvCache`, but that is not what
inventory generation instantiates. The actual chain is:

1. `kernel/src/arch/x86_64/syscall.rs:4748` computes `prompt.len() + max_new`; `:4759` calls prefill.
2. Persistent prefill constructs `InventoryDecodeState::new` at `:4658`.
3. `kernel/src/ai/qwen_inventory.rs:108` stores **Qwen2KvCacheSet**; its constructor calls that set's
   `new` at `:132`.
4. `kernel/src/ai/forward_logic.rs:531` allocates the layer Vec; `:534` creates each layer.
   Each layer holds two **Vec<f32>** (`:334`) and allocates them with **vec![0.0; elements]**
   (`:348`, `:349`). These use the kernel heap. They do not return ENOMEM on allocator exhaustion.

`GovernedKvCache::pre_reserve` (the actual method name, `kernel/src/ai/kv_cache.rs:59`) does create
arena tensors through `allocate_writable_on` at `:171`. On CPU those reach the buddy allocator at
`kernel/src/ai/tensor.rs:243`, `:522`; an accelerator home can instead select device storage.
But a kernel-source symbol search finds no consumer of `GovernedKvCache` outside its own module.
Even that unused implementation contains infallible metadata allocations (`kv_cache.rs:73`, `:172`).
The NOTE's blanket assertion at `:21` that every allocation is already fallible is therefore false.

**Concrete discriminator:** construct inventory decode state for the 0.5B at context 4096:
24 layers × 2 K/V × 2 heads × 64 dimensions × 4096 × 4 bytes = **96 MiB of heap KV**, rather than
buddy tensor claims. For the 7B shape already tested in `kernel/src/ai/model_region_logic.rs:583`,
28 × 2 × 4 × 128 × 4096 × 4 = **448 MiB**. An admitted inventory of that shape with less than that
heap available reaches infallible allocation failure, not a clean per-call ENOMEM. This is a source
counterexample, not a new 7B boot/OOM execution. `working_bytes` is only a host sizing helper today
(`kernel/src/ai/mod.rs:71`); its comment claiming admission allocation (`model_region_logic.rs:265`)
is not an implemented guarantee.

The per-call timing portion of Seat N's finding **passes**: KV is created for generation and owned by
the local decode state, not by model admission. A small loading high-water is consistent with that
timing and does not identify the allocator used later. The reported **6.4 MB** loading peak is not
independently verified: the pinned NOTE records **2,891,048 bytes used at load end** (`:23`), which
is not the peak, and supplies no 6.4 MB run log. Neither figure measures full-context decode demand.

### 8. A versus B: own the resource to make admission honest

**Choose A's ownership guarantee; B does not meet “admitted means able to decode.” Neither proposal
as written fixes the current heap-backed consumer without additional work.** Claiming spare buddy
blocks cannot fund a Vec from the already committed, separate kernel heap. A must connect the reserve
to the actual inventory cache, either by explicitly migrating that cache to block-backed storage or
by keeping its heap representation and preallocating it fallibly at admission as r3 originally asked.

| Question | A: claim and retain KV blocks with weights | B: check room, keep per-call allocation |
|---|---|---|
| Admission guarantee | After wiring the real consumer, prevents two model loads from promising the same KV memory. One reserved-context decode has owned KV even if ordinary allocations consume later free frames. Requires actual buffers, metadata and their consumer, not just a byte counter. | Does not reserve anything. Even after moving per-call KV to buddy storage, another load or ordinary allocation may consume the observed supply before generate. With today's heap-backed cache, checking buddy supply is additionally checking the wrong pool. |
| Claim hold bound | Current hold is O(T × MAX_ORDER), with at most three zones (`kernel/src/mm/frame.rs:743`). Appending K=2L KV plans changes it to **O((T+2L) × MAX_ORDER)**. Cap/check the combined plan count, size all arrays fallibly and sort the combined list before the hold (`kernel/src/ai/model_stream.rs:127`); the old 4096-weight-tensor witness no longer establishes the combined bound. No zeroing, arena publication, handoff mutex or drops under FRAME_ALLOC. Tails and rollback remain after the hold (`frame.rs:930`). | Weight claim remains O(T × MAX_ORDER); fixed per-order demand counters can add an order-bounded check. Exact mixed-order KV feasibility needs a bounded per-order simulation or equivalent, not a free-page sum or a single unrelated-order floor. Do not add a free-list walk or an unbounded per-layer traversal inside the hold. |
| Refusal cells | Extend the five claim refusals to combined ownership: KV too large, KV fragmentation after weights were claimed, floor breach caused by KV, plan mismatch and split-induced floor breach must restore all claims. Exercise heap preparation failure before claim; partial reads, stale/truncated input and publication failure after claim must release both weights and KV. Existing streamed refusal baselines are at `kernel/src/test_harness.rs:15297`, `:15555`, `:15575`, `:15616`; extend their ownership/accounting coverage. | Add an admission refusal where weights fit but prospective KV + eviction floor do not, with rollback. Keep existing weight/refusal cells. Also demonstrate two admitted models or an intervening ordinary allocation consuming the supposed KV allowance; the resulting decode refusal is an admitted limitation, not honest reservation. Per-call allocation must first become fallible if clean ENOMEM is promised. |
| Failure left open | KV reservation alone does not reserve logits, activation/FFN scratch, GDN state or other decode heap allocations. Heap exhaustion can still stop the first decode. Oversized context and a second simultaneous decode also exceed the one-reserve promise. | The admission-to-use race remains even with a correct demand calculation and enough memory at admission. The present infallible heap KV path can abort rather than refuse when that race or ordinary heap pressure wins. |

For an implementation I would first correct the NOTE, then build an owned, fallible product-context
reserve consumed by **InventoryDecodeState**, preserving the off path. Keeping the existing heap
cache and reserving it before the weight claim is the smaller correction: it leaves the existing
FRAME_ALLOC hold bound unchanged and drops the prepared heap reserve if the weight transaction or
subsequent load fails. If the chosen architecture is block-backed A, that is a real decode-storage
refactor and needs output-equivalence, backing/stride and OOM tests; an unused GovernedKvCache is not
proof it is already integrated.

For either representation, lease the reserve to one decode, reset used lengths before reuse, and
return it on normal completion, error and cancellation. A request using fewer tokens must keep the
backing allocation's stride correct (`kernel/src/ai/forward_logic.rs:418`). Release the per-model
handoff lock before arena/frame cleanup. A second decode or larger context needs an explicit busy /
fallible fallback policy; the one-reserve guarantee must not silently cover both. To claim the
dispatch's full “can decode” property, reserve or otherwise bound the remaining heap demand too;
KV ownership alone proves only the KV part.

## Validation and limits

RAG health at `127.0.0.1:8404` returned connection refused; used direct pinned reads. No sub-agents.
Executed pinned host test sources with `rustc --edition=2024 --test`: **model-logic 22/22 PASS** and
**heap-policy 12/12 PASS**. Compared the rebased patch IDs and all nine loader reason pairs.

Executed the final order cell using the prior relay-632 allocator adapter, whose production allocator
sources are unchanged in this reviewed range: **off 16/16 PASS, on 18/16 PASS**, with a 768 MiB primary
span that cannot supply order 18. Forcing the on ceiling to 16 exits 101 at
`reason=order_16_alloc_free_coalesce`. Compiled and executed the actual extracted Rust feature parser
and needle expression for absent, exact, comma/tab-delimited and similar-name tokens; the on needle
rejects the 16/16 log. Reproduced A1 with the extracted helper and minimal collaborators. Scratch
sources/binaries are under `/tmp/chad-relay636`; they are not committed.

QEMU is unavailable. No QEMU, full kernel clippy, real-model acceptance, loading-peak measurement,
close-gate run or disk reclaim is claimed. This RETURN is the only tracked change on
`codex/m1-d-e-h-chad`; unrelated pre-existing untracked content is untouched.
