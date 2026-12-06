<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 667 — Seat N Qwen3.5 GDN reserve review (Chad)

**Verdict: FAIL / open.** The checked buffer sizes, four-buffer unwind, fit,
reset, lease-last ordering and joint return pass inspection and the focused
host probes below. F1 leaves reserve preparation capable of aborting on OOM;
F2 leaves the scenario's stronger proof claims open. No implementation changes.

Reviewed `claude/ot128-gdn-reserve`, `2f9568e1c..c22f33aaf`:
`93b1a02e6` and `c22f33aaf45d226b28a8b4af49c261afa0e2ddad`.
All source line numbers below refer to that head.

Fetched and read the requested relay-636 dispatch. Its older M1d/e/h scope and
destinations differ from this relay; this RETURN follows relay 667's explicit
GDN scope, `codex/gdn-reserve-chad` and this filename. The RETURN branch starts
at fetched `origin/main` (`0f6f63d2f`). The target was inspected in a detached
worktree. RAG `127.0.0.1:8404/health` refused the connection; read files directly.
No close-gate run or disk reclaim.

## Findings

### F1 — Make the new preparation scratch allocations fallible (P1)

`kernel/src/ai/qwen_inventory.rs:910` calls `resolve_schedule` while building
the reserve, after the KV allocation. Its explicit-schedule path allocates with
`Vec::with_capacity` (`kernel/src/ai/model_logic.rs:1258`); the synthesized
schedule uses `vec!` (`:1302`). Neither allocation can return an OOM error to
`prepare_gdn_reserve`. Then `gdn_expected` calls `gdn_config_in` (`qwen_inventory.rs:801`),
which builds candidate names with infallible `format!` allocations
(`:984`, `:2167`, `:2171`, `:2185`). Checking the expectation vector with
`try_reserve_exact` at `:797` does not cover those allocations.

**Concrete input/failure:** use the committed, valid three-layer
`gdn_reserve_kat.neom`; let validation and KV preparation succeed, then fail
the schedule vector allocation, or let that and the expectation vector succeed
and fail the first candidate-name allocation for layer 1. The result is an
allocation failure/abort, rather than `GdnReserveError::OutOfMemory` and
`ENOMEM`. The four-buffer fault hook never visits either allocation
(`qwen_inventory.rs:770`, `:932`). Thus the four-buffer guarantee passes, but
the broader “prepared fallibly” guarantee does not.

I reproduced the callees' behavior with a host global allocator returning null
for the next allocation: after validating the real KAT, calling the actual
path-mounted `model_logic::resolve_schedule(bytes, &validated.header, 3)`
terminated with SIGABRT, `memory allocation of 24 bytes failed`. Calling the
verbatim extracted `gdn_layer_tensor_candidates(1, "in_proj_qkv.weight")`
under the same failpoint terminated with SIGABRT, `memory allocation of 40
bytes failed`. These are host callee probes, not a kernel load execution.

Use a fallible schedule reader and fallible or stack-backed name construction
for reserve preparation; propagate allocation failure as OOM. Add fault cells
for these scratch allocations, including after KV exists. The pre-existing
per-call path can retain its current behavior. Name construction also remains
an infallible scratch allocation before a reserved decode's lease, so a zero
net heap delta is not an assertion that construction never calls the allocator.

### F2 — Tighten the scenario's proof claims (P2)

At `kernel/src/test_harness.rs:15760`, the four prompt outputs overwrite one
another. Collection starts at `:15766`, so comparison at `:15809` covers seven
logit vectors (last prompt token plus six generated-token forwards), not all
ten advances. This falls short of “every step's logits” at `:15672` and `:15741`.
**Concrete counterexample:** change only the returned logits at prompt position
0 on the reserved path, preserving its recurrent/KV updates and all subsequent
outputs. Prompt `[3, 7, 1, 12]`, six generated tokens, still passes this comparison.
Collect each prompt result too, or narrow the claim explicitly.

Other limits of the stated scenario evidence:

- `lease_heap` compares live bytes before and after `new` (`:15752`, `:15755`),
  while `gdn_expected` allocates and frees metadata/names before returning
  (`qwen_inventory.rs:797`, `:984`). It proves zero retained heap growth, not
  zero allocation calls during construction. The actual take/reset tail is
  allocation-free by inspection.
- The “unchanged” checks compare layer count and only the first recurrent
  buffer address (`test_harness.rs:15859`), not every buffer/content/counter.
  The first decode at `:15837` resets the reserve before the refused-fit cells.
  A mutation that clears free state on a refused fit would escape this oracle.
  Dirty the returned state first and compare a full fingerprint on refusal.
- The error cell passes `u32::MAX` to a newly constructed, unused state
  (`:15867`). Embedding rejects it before a layer runs
  (`qwen_inventory.rs:471`, `:1933`). This tests post-lease early-error return;
  advance a valid token first to test return after dirty state exists.

## Requested checks

| Check | Result and evidence |
|---|---|
| 1. Checked sizes; OOM at each of four buffers frees everything | **PASS for sizes and the four buffers; FAIL for fully fallible preparation (F1).** `ops/gdn.rs:435` checks both recurrent products, key/value products, doubling, addition and convolution product; the tap subtraction follows the `>1` check. `qwen_inventory.rs:822` computes both lengths before either buffer allocation; `:775` uses `try_reserve_exact` before resize. A failed second buffer drops the first; `:873` drops earlier layers on error. `model.rs:143`, `:154` drops the already prepared KV on GDN OOM; `:172` also makes the slot fallible. `model_errno` maps OOM to ENOMEM (`model.rs:812`). Actual allocator failures at all four GDN buffers passed the extracted-source unwind probe. |
| 2. Fit covers index, config_ref, complete geometry and lengths | **PASS.** `qwen_inventory.rs:884` requires identical layer counts and ordered matches; `:840` checks index, config_ref and both lengths. `:754` compares all seven config fields, including epsilon bits. KV checks count, config and context (`forward_logic.rs:599`). Mismatch restores the same reserve before Busy (`qwen_inventory.rs:274`); leased/too-small also return Busy. This establishes layout compatibility, not distinct weight/model identity; different weights with identical geometry can safely use freshly reset storage. |
| 3. Reset clears both buffers/counters and KV used_len, without allocation, after unlock | **PASS.** Explicit `drop(free)` precedes `reserve.reset()` (`qwen_inventory.rs:269`). `DecodeReserve::reset` resets both parts (`:688`); each GDN layer fills both vectors and clears steps/carried (`:852`); KV reset visits each layer (`forward_logic.rs:614`) and clears used_len (`:385`). The focused host probe armed a fail-next allocator across reset and observed no allocation call, unchanged live bytes and all buffers/counters zero. |
| 4. No allocation/resource teardown under slot lock; lock order unchanged | **PASS for the production change.** All table/shape/expectation work occurs before the take. Under the guard (`qwen_inventory.rs:263`) only take, scalar/length fit checks and restoration occur. A rejected take restores into None; Drop also replaces the exclusively leased None slot (`:123`). Consequently these assignments do not destroy an old reserve under the guard. Empty placeholders allocate nothing; slot Arc release and the expectation-vector destruction happen after guard release. No new lock, arena/frame acquisition or cross-CPU wait appears under this lock. See pitfall table below. |
| 5. Per-call path and off build unchanged | **PASS in behavior/source audit and compile checks.** Off still allocates KV at `qwen_inventory.rs:186` and GDN through the existing constructor at `:204`. Feature-on/no-reserve uses that same GDN constructor (`:230`) and old KV constructor (`:281`). `GdnLayerCache::new` and `GdnStateSet::new` retain their old bodies (`:581`, `:605`). Geometry helpers now delegate through lookup adapters (`:961`, `:1651`, `:1799`), preserving first-name resolution and checks. New reserve types/paths require `model-stream-load` + `real-lm`; GDN storage also requires the walker. |
| 6. Scenario, fixture and mutations prove their claims | **FAIL / open as stated: F2.** The byte oracle regenerates, validates and compares the complete committed binary (`tools/neomc/tests/gdn_reserve_kat_fixture.rs:24`, `:54`); passed. Kernel-parser host KAT verifies config and the attention/GDN/GDN schedule (`tools/ai-ops-tests/src/lib.rs:633`); passed. The four fault cells require OOM, consumed hook, zero heap/frame deltas (`test_harness.rs:15703`). No-reset and always-fit mutations are valid discriminators for reset and mismatch; focused host mutations failed with the expected reasons below. Full QEMU scenario/mutation execution is unverified here. CI adds clippy coverage, not execution evidence (`.github/workflows/ci.yml:1592`); xtask registration is `tools/xtask/src/main.rs:6077`. |

The admission ordering is correct independently of F1: whole-file load prepares
at `model.rs:225` before weight allocation (`:247`); streamed load prepares at
`model_stream.rs:146` before the block claim (`:196`). Table and built-model
geometry share `gdn_config_in` (`qwen_inventory.rs:967`, `:975`, `:916`). The
lease is the last fallible boundary: after a successful take there is only
unlock, infallible reset, Arc clone and Self construction (`:269`, `:302`;
`decode_logic.rs:37`). Drop returns KV and GDN in one reserve (`:123`).

## Concurrency-pitfall consultation

Consulted `docs/concurrency-pitfalls.md`: CP-1/2/3 at `:173`/`:202`/`:254`,
CP-64/74 at `:3055`/`:3515`, CP-91/111 at `:4152`/`:4820`.

| Class | Assessment and discriminator |
|---|---|
| CP-1 | **Guards/preserves existing order.** Same per-model slot, no nested global acquisition while held (`qwen_inventory.rs:263`). Shape lookup's arena mint occurs before it (`:216`, `:1660`). The slot remains unordered SwitchMutex level 0 (`sync/switch_mutex.rs:150`), so this is a source audit, not new lockdep coverage. |
| CP-2/3 | **Guards.** No I/O, cross-CPU wait or allocator operation inside the production slot hold. Busy/mismatch cells exercise refusal; the source trace establishes the absence of nested operations. These are not SMP stress tests. |
| CP-64/74 | **Guards reset placement; preserves caller policy.** Potentially large zero fill is after unlock (`qwen_inventory.rs:269`). Product generation enters the existing inference stack (`arch/x86_64/syscall.rs:5003`), whose closure enables interrupts (`mm/inference_stack.rs:360`); preload likewise uses that stack (`boot_modules.rs:635`). No new IF-off wrapper or stack-local state buffer. The tiny fixture does not prove real-model reset latency or universal caller IF state. |
| CP-91/111 | **Guards resource release.** Busy restores the taken object into None; return writes into the slot held empty by its unique lease (`qwen_inventory.rs:123`, `:274`). No last KV/GDN owner is destroyed there. Allocation-failure unwind is before any slot hold/claim. Existing Model/tensor teardown policy is unchanged. |

## Validation performed

- `cargo test -p neomc --test gdn_reserve_kat_fixture`: **1 passed**.
- `cargo test -p ai-ops-tests checked_state`: **1 passed**.
- `cargo test -p ai-ops-tests gdn_reserve_kat_fixture`: **1 passed**.
- `cargo test -p ai-ops-tests --features phase9-real-quant,phase9-avx2-matmul gdn_`:
  **6 passed**; the optional real-model test may return early without its
  external fixture, so this is not a real-model runtime claim.
- Kernel `cargo clippy -Zjson-target-spec ... -- -D warnings -A dead_code`:
  **passed** for `neo-test-gdn-reserve`,
  `real-lm,ot16-graph-walker,phase9-data-driven-config` (reserve off), and
  `real-lm,model-stream-load,model-boot-module` (reserve on, walker off).
- Temporary host probes copied the actual GDN config, checked-size, reserve
  constructors, fits and reset bodies verbatim from the reviewed source, with
  a tracking/failing System allocator. Failure allocations 2..5 (after the
  layer vector) each returned OOM with zero live-byte delta. They also tested
  each geometry/index/ref field and each buffer length independently.
  Baseline exit **0**; replacing GdnStateSet reset with an empty body exited
  **101**, `reason=gdn_reserve_reset`; replacing its fit body with `true`
  exited **101**, `reason=gdn_reserve_busy`. This checks those production
  bodies, not the kernel scenario's full assertion/control flow or KV unwind.
- F1 fail-next probes: **SIGABRT x2**, as detailed above.

QEMU is unavailable in this environment; no QEMU scenario or kernel mutation
run is claimed. Temporary probes stayed outside the repository; the reviewed
target remained byte-for-byte unchanged. Sparse KV remains out of scope.
