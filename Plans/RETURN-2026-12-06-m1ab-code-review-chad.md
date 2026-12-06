<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 614: OT-128 M1a/M1b code review (Chad)

**Verdict: FAIL on the strict no-panic/CP-60 requirement (F1).** The allocator mechanics, all five ordinary
refusals, exact-prefix ownership and the three requested mutation discriminators pass. F1 is an inherited
assertion reached by the new transaction, not a newly introduced corruption bug. It requires a corrupt free-list
marker; no valid-plan, intact-list refusal was found to panic.

Reviewed the requested `claude/ot128-m1-large-models` range **`e8cb2081e..eb63a40f8`**, full head
`eb63a40f8655924f939b3593c5d976e45bff2367` (two commits, 14 files). The fetched branch has advanced; this review
uses the pinned head throughout. All implementation citations below are **at that head**, not at the RETURN
branch's current files. Read revision 4 of `docs/NOTE-2026-12-06-ot128-m1-large-models.md`, Jarvis's four design
RETURNs and the applicable `docs/concurrency-pitfalls.md` entries. Delivery follows
`Plans/DISPATCH-2026-12-06-relay-614-m1ab-code-review.md` from fetched `origin/main`.

| Dispatch item | Result | Evidence / conclusion |
|---|---|---|
| 1. Feature off equals today's allocator | **PASS** | `kernel/src/mm/frame.rs:65`, `:159`, `:207`: MAX_ORDER remains 16 with real-lm, 14 without; the old trim/decomposition is retained. The reviewed pre-change allocator/caller files also match fetched main. The unconditional counters add storage and bookkeeping but do not affect decisions. The new DMA guards return the same pre-existing errors for excessive orders, now before acquiring FRAME_ALLOC. `kernel/src/ai/mod.rs:69` and `kernel/src/ai/tensor.rs:169` gate the new logic and exact-storage field. No feature-off change to allocation choice, free-list topology, caller results, ABI cap or loader path found. |
| 2. Legacy order pins | **PASS** | `kernel/src/arch/x86_64/syscall.rs:1836`, `kernel/src/drivers/block/dma.rs:79`, `kernel/src/drivers/dma_arena.rs:126`, `kernel/src/drivers/graphics_arena.rs:228` use LEGACY_MAX_ORDER. Under real-lm, a 256 MiB + 4096 public tensor remains over the cap; the same size DMA request is refused. Without real-lm the legacy cap remains order 14. Other production block callers are IOMMU order 0 (`kernel/src/drivers/iommu/mod.rs:115`) and HostTensorStorage (`kernel/src/ai/tensor.rs:453`, `:494`); the latter retains usize order/length and whole-order free for ordinary storage (`:621`), so its larger blocks do not become incorrectly freed or truncated. No other caller found that receives an order-17/18 block it cannot represent/free. |
| 3. Per-order counters | **PASS** | All list writes are centralized: push `kernel/src/mm/frame.rs:283` / increment `:294`; nonempty pop `:301` / decrement `:322`; successful unlink `:333` / decrement `:351`. Bootstrap `:200`, legacy bootstrap `:272`, admission `:781`, recursive split `:382` and coalesce `:417`/`:422` all use these operations. No bypassing list-edit path found, including scenario drain `:984`. Counter/list cross-checks pass in the extracted scenario. |
| 4. Primary zone layout | **PASS** | `kernel/src/mm/frame.rs:189` uses separate aligned-down base and inward-rounded owned bounds. `kernel/src/mm/module_reclaim_logic.rs:173`, `:185`, `:219` align down, round inward with overflow checks and advance a contiguous cursor by each emitted block. This covers each whole page once. Coalescing only merges a buddy actually found in this zone's list (`kernel/src/mm/frame.rs:417`), including when arithmetic points below owned start. The committed unaligned/sub-1-GiB/Jarvis-span layout test at `tools/module-reclaim-logic-tests/src/lib.rs:237` passes. |
| 5. Exact blocks and storage drop | **PASS** | `kernel/src/mm/frame.rs:649` accounts the whole claim, `:660` returns precisely tail pieces and `:670` frees precisely prefix pieces, each through ordinary coalescing/accounting `:678`. `kernel/src/ai/model_region_logic.rs:45`, `:57`, `:107`, `:125` implement allocation-free, aligned, contiguous decompositions. `kernel/src/ai/tensor.rs:543` records the plan; exact Drop at `:617` exits before whole-order Drop. Three pages of order 2 and all eight real-address sentinel cells pass in the host extraction. |
| 6. Claim transaction and five refusals | **FAIL only on F1; other requirements PASS** | `kernel/src/mm/frame.rs:705` reads prepared slices, pops/splits without heap allocation, logging, waits or list walks, and checks counters (`:430`, `:633`). Work is O(tensors x MAX_ORDER), with at most three zones. `:733` includes the floor-breaching block. `:849` ends the claim hold before tail return (`:853`) or whole-block rollback (`:860`). All five refusal cells restore counters and frames_in_use; details below. The transitive debug assertion contradicts the unconditional no-panic claim. |
| 7. Locks, IRQs and pitfall table | **FAIL only on CP-60 / F1** | No new lock order, ISR caller, wait or mapping found. `kernel/src/mm/mod.rs:461` is the existing IRQ-masking FRAME_ALLOC wrapper; the new claim takes only that lock. The full pitfall-table assessment is below. |
| 8. Tests can fail | **PASS for the named behaviors and mutations** | `kernel/src/test_harness.rs:14734`, `:14798`, `:14842` assert exact accounting, eventual coalescing and refusal restoration. All three mutations fail in the extracted committed scenario, as detailed below. The tests have limited zone coverage and the printed hold timing is a sample, not a proven worst-case bound. |
| 9. Syscall | **PASS** | The entire syscall diff is the comment and MAX_TENSOR_BYTES constant at `kernel/src/arch/x86_64/syscall.rs:1832`. Its numeric value remains the legacy value; no syscall number, handler, argument, descriptor or return ABI changes. |

## F1 — the claim still has a panic path under FRAME_ALLOC

`claim_exact` calls `BuddyAllocator::allocate_block` (`kernel/src/mm/frame.rs:721`), which calls the zone allocator
(`:553`), then `pop_block_from_free_list` (`:369`). In debug builds, pop asserts the free-list marker at **`:311`**.
That assertion executes inside the hold opened by `claim_model_blocks` at **`:849`**. Therefore the comment
at `:697` and the CP-60 table's unqualified “no logging or panic path in the hold” are false.

Concrete input: an otherwise nonempty order-0 free list, its head's `debug_marker` changed to zero (for example by
a stale write), one `exact_block(1, 18)` plan, one output slot and `BlockFloor { order: 0, count: 0 }`, in a debug
build. The new transaction reaches the assertion rather than returning an error. A scratch host probe of the
pinned allocator reproduced:

```text
frame_alloc_held=true
buddy: free-list corruption at order 0 — marker 0x0 != expected 0xdeadbeefdeadbe00
```

The host panic exits 101; it does not simulate the kernel's panic teardown. The kernel consequence is documented
in `docs/concurrency-pitfalls.md:2930`: the neo-test panic path flushes the block sink, allocates a DMA buffer and
can reenter FRAME_ALLOC, so the assertion can fail to report or deadlock. The five ordinary refusal cells cannot
exercise this condition because their lists are intact. This assertion predates M1; the new transaction nevertheless
inherits it and does not meet the dispatch's explicit stronger claim.

Keep corruption detection, but arrange for this transaction to return an allocator fault and diagnose it after
releasing the hold, or explicitly obtain a scope ruling excluding invariant-corruption assertions from the
no-panic requirement. Removing the assertion alone would conceal the underlying corruption.

## The five refusal cases

All of these **PASS** for `claim_model_blocks`, including deferred cleanup. `claim_exact` itself deliberately
returns ownership of the partially claimed blocks; it does not promise restoration before its caller frees them.
Restoration is measured after the wrapper returns, without competing allocations in these cells.

| Case | Concrete input / discriminator | Result and source |
|---|---|---|
| Below floor | Claim an order-18 block while floor count equals all available order-18 supply | Breaching block counted and freed whole; counters and frames_in_use restored. `kernel/src/test_harness.rs:14911`; `kernel/src/mm/frame.rs:733`. |
| F1 split from relay 610 | Drain matching order-17 blocks, claim order 17 by splitting order 18, preserve the original order-18 supply as floor | Cleanup includes the split block and coalesces to the original order-18 inventory. `kernel/src/test_harness.rs:14924`; pure order-16/order-15 counterpart `kernel/src/ai/model_region_logic.rs:347`. |
| Fragmented | Request one more order-18 block than supply, after earlier blocks were claimed | Returns the failing index, excluding the unallocated block; all earlier claims return whole. `kernel/src/test_harness.rs:14938`; `kernel/src/mm/frame.rs:721`. |
| Too large | Valid order-17 plan followed by `ExactBlock { order: 19, frames: 1 << 19 }` | Too-large refusal at index 1; earlier claim restored. Short-circuit order validation avoids an invalid shift. `kernel/src/test_harness.rs:14950`; `kernel/src/mm/frame.rs:715`. Zero frames and frames beyond the stated order also return this refusal. |
| Plan mismatch | Two plans with one output slot | Refuses before any allocation or output write; cleanup count zero. `kernel/src/test_harness.rs:14963`; `kernel/src/mm/frame.rs:711`. |

## Pitfall table checked against the bank and code

| Class | Assessment |
|---|---|
| CP-1/2/3 | **PASS.** One existing FRAME_ALLOC hold, no nested lock, I/O, wait or barrier in `kernel/src/mm/frame.rs:705`. Host concurrency phase 1 at `kernel/src/ai/model_region_logic.rs:411` and separately funded phase 2 at `:479` pass. These are model discriminators, not kernel IRQ/concurrency execution. |
| CP-60 | **FAIL, F1 above.** The bank's title concerns lazy live-state capture, but its assertion-placement subsection explicitly covers this panic-under-FRAME_ALLOC hazard. Ordinary refusals return values; transitive debug corruption reporting still panics under the lock. |
| CP-64/74 | **PASS on the claim mechanism.** Counter supply and pop/split give the stated complexity. No coalescing list walk is inside the claim hold; tails and rollback follow it. DMA caps remain legacy. The 4096-plan scenario is at `kernel/src/test_harness.rs:14975`. Its TSC sample is not an adversarial worst-case latency proof: it does not deliberately create fragmented lists or enforce a deadline. QEMU timing remains unverified in this review. |
| CP-91/111 | **PASS within this range.** The claim only borrows Copy plans/output slots. Wrapper cleanup at `kernel/src/mm/frame.rs:850` and release at `:876` perform plain-storage frees outside the claim hold, with no hidden Arc/Pmap teardown or wait. Exact Drop takes the same existing frame lock and adds no mapping teardown. Current scenario callers release without another global lock; future M1c publication/drop call sites remain to be reviewed. |
| CP-4/5/8 | **N-A is correct.** Existing HHDM translation only (`kernel/src/mm/frame.rs:284`, `kernel/src/ai/tensor.rs:567`); no new mapping, page-table publication, shootdown target or readiness protocol. |
| CP-62 | **N-A for the lifetime hazard is correct.** Boot-module borrowing, ownership lease and reclaim planning are unchanged. Admission uses the effective maximum and gains counters (`kernel/src/mm/frame.rs:769`), but no new handoff of still-borrowed module memory is introduced. The quoted boot_module_reclaim PASS is not independently rerun here. |

No requested table row is missing and neither N-A hides a new mapping or module-lifetime change.

## Validation, controls and a remaining blind spot

RAG health at `127.0.0.1:8404` returned connection refused. Used direct file reads as the dispatch permits.
Executed the pinned pure module with `rustc --edition=2024 --test`: **10/10 PASS**, including both threaded
concurrency phases. Extracted and executed the committed primary-layout test with its actual helpers: **1/1 PASS**.

A scratch Linux host adapter compiled the pinned frame allocator with minimal PhysAddr/PhysFrame/Limine/HHDM
adapters and a host mutex, anonymous virtual backing, the extracted exact-storage constructor/Drop, and the
committed `run_model_stream_blocks` body. Baseline: **PASS, cells=8 refusals=5 hold_measured=1**. This exercises
real addresses, intrusive list edits, coalescing, accounting and the same scenario assertions. It does not execute
the kernel lock wrapper, IRQ handling, QEMU, an ISR or the kernel panic sink. Host TSC cycles are not TCG evidence.

Each requested mutation was applied separately to the scratch sources and restored:

| Mutation | Observed discriminator |
|---|---|
| Exact storage frees the whole order | Exit 101, `head_free_not_conserved` at `kernel/src/test_harness.rs:14776` |
| Breaching block is raw-pushed into its owning zone, accounting undone, returned count excludes it | Below-floor cell passes, split-floor cell exits 101 with `refusal_changed_allocator` at `kernel/src/test_harness.rs:14849`; order 18 becomes two order-17 blocks |
| Successful claim does not return tails | Exit 101, `exact_frames_not_counted` at `kernel/src/test_harness.rs:14734` |

A plausible defect none of these tests catches: accidentally searching only the **first admitted slot** when routing
frees in `kernel/src/mm/frame.rs:571`. The scenario admits only one additional zone (`kernel/src/test_harness.rs:14884`)
and refusal snapshots cover only zone indices 0 and 1 (`:14828`); the pure Pool has no zone addresses. Such a defect
would refuse/leak exact prefixes from admitted slot 2 while all these tests still pass. The current routing loop
correctly searches every admitted zone; this is a coverage limit, not an observed implementation bug.

Docs-only delivery on `codex/m1ab-code-review-chad`. No implementation edits, close-gate run or disk reclaim.
Streamed reads, commit recheck, loader pause point, QEMU concurrency phases and measured floor values are excluded
as the dispatch specifies.
