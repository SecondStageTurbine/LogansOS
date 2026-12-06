<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 611: OT-128 M1 revision 4 narrow re-check (Jarvis)

**Verdict: PASS as a build specification. Relay-610 F1 and F2 are CLOSED. M1a/M1b kernel code may start.**
The prior design closures stand. This clears the two remaining design findings; kernel implementation,
address-aware allocator checks, lock-hold measurements and QEMU/hardware acceptance remain the specified work.

Reviewed `claude/ot128-m1-large-models`, **`eb08ebe6..d811b7be`**, full head
`d811b7be087cc81532245d8f6465fee49305eec9`. The diff changes only the NOTE and pure logic. Citations below
refer to that head: **NOTE** = `docs/NOTE-2026-12-06-ot128-m1-large-models.md`;
**logic** = `kernel/src/ai/model_region_logic.rs`.

Read the requested dispatch from fetched `origin/main` and relay 611 in `Plans/RELAY-QUEUE.md:450` at
`6a43431b7` (the queue supplies this narrow scope and delivery names). Delivery branch:
`codex/m1-design-recheck3-jarvis`. RETURN: `Plans/RETURN-2026-12-06-m1-design-recheck3-jarvis.md`.

| Requested item | Status | Section / evidence |
|---|---|---|
| F1: retain the floor-breaching block in cleanup and coalesce after the lock | **CLOSED / PASS** | The design → M1b → A bounded hold, **(r4)** floor-breach cleanup: NOTE `:99–109`; `Pool::claim`, logic `:203–218`; `Pool::release`, logic `:224–239`; regression `:339–362` |
| F2: separately fund two-load and ordinary-allocation phases, with achievable outcomes in both builds | **CLOSED / PASS** | Tests and gate → **(r4)** concurrency discriminator: NOTE `:191–212`; phase 1 `:198–203`, phase 2 `:205–209`; committed two-thread phase-1 host test, logic `:402–468` |
| State the floor as an admission invariant, not a fence against ordinary allocations | **CLOSED / PASS** | The design → The floor is in blocks → **(r4)** What the floor promises: NOTE `:130–134`; concurrency qualification `:211–212` |

## F1 — CLOSED: the breaching block is owned until deferred cleanup

`claim` now returns `Err((BelowFloor, index + 1))` after taking the breaching block (logic `:213–218`).
It neither pushes that block raw nor runs a searching coalescer inside the claim hold. The caller's cleanup
slice therefore includes every owned whole block, including the last one. NOTE `:101–109` explicitly requires
ordinary coalescing free after the lock. Fragmentation still returns `index`, correctly excluding the block
that could not be allocated (logic `:203–211`).

The committed `a_floor_breach_returns_the_split_block_whole` uses the exact counterexample: one free order-16
block, one order-15 claim, and an order-16/count-1 floor. It asserts cleanup count 1, releases that block,
then checks equality with the original pool and restored `supply(16) == 1` (logic `:344–361`). It passes.
In scratch variants, restoring the old raw-push/count-0 refusal fails the cleanup-count assertion; retaining
count 1 but reverting release to a raw push fails pool restoration with two order-15 blocks. A supplemental
host assertion also successfully reallocates the restored order-16 block with no floor.

The count model's coalescing is sufficient for this split/refusal discriminator. It cannot establish that
arbitrary equal-order blocks are physical buddies; logic `:224–228` explicitly delegates address-based
coalescing to the kernel. The implementation must use the actual buddy relation, as today's allocator does
in `kernel/src/mm/frame.rs:322–353`, and deliver the previously specified real-address rollback/tail checks.
This is a design closure, not evidence that those kernel checks have already run.

## F2 — CLOSED: each concurrency phase has enough capacity

The barrier remains between observation and claim in the broken control, and before the single atomic hold
in the real build, never waiting while holding the allocator lock (NOTE `:191–196`).

Phase 1 contains only the two loads, two order-16 blocks and the one-order-16 floor. Both broken observations
can pass before either claim; both broken claims fit and consume the floor. The real transaction admits one,
refuses the other and releases its refused block. The committed two-thread host test checks these outcomes
(logic `:408–468`); its model cleanup shares the mutex hold for brevity (`:442–445`), while the kernel contract
requires cleanup after the claim hold (NOTE `:101–109`).

Phase 2 adds a separately funded order-0 page for the one-page ordinary request (NOTE `:205–209`). Both
`take_order` (logic `:174–187`) and the existing allocator (`kernel/src/mm/frame.rs:297–314`) try the requested
order before splitting a larger block. Thus the ordinary request consumes that page regardless of its order
relative to the loads, leaving their two order-16 blocks unchanged. The real build can require exactly one
admitted load, an intact floor and successful ordinary allocation; the control can require both loads
admitted, a breached floor and successful ordinary allocation. The old capacity contradiction is gone.

Supplemental scratch checks exercised every post-barrier participant order: two orders for phase 1 and six
for phase 2, in each build (16 cases total). Both broken observations were fixed before the barrier;
ordinary allocation used a no-floor claim and was checked to consume only its supplied page. Every stated
outcome passed. These supplement the committed phase-1 host test; phase 2 remains a required kernel/QEMU
discriminator rather than a newly committed host test in revision 4.

NOTE `:130–134` now expressly limits the floor to model admission. Other allocations can subsequently spend
that headroom. The earlier unfunded ordinary-page-first/after-load schedules therefore do not violate this
contract, and NOTE `:211–212` excludes them from phase 2's funded setup. There is no claim of a global reserve
fence or guaranteed later migration capacity under arbitrary competing ordinary allocations.

## Validation and scope

RAG health at `127.0.0.1:8404` returned connection refused; used direct reads as the dispatch permits.
Compared the exact requested diff with the relay-610 RETURN and read the relevant NOTE, pure logic and buddy
allocation/free paths. Compiled the pinned pure module with `rustc --edition=2024 --test`: **8/8 pass**.
With the two supplemental scratch tests: **10/10 pass**. Both F1 mutation controls fail as described above.
Scratch sources and binaries stayed outside the repository.

The older summary prose at NOTE `:79–83` still describes immediate tail return/rollback, and `:115` still
names `Pool::take_all`. As in relay 610, the explicit r3/r4 preparation and deferred-cleanup rules govern;
these editorial remnants do not reopen F1 or F2.

Docs-only RETURN: no kernel changes, close-gate run, QEMU, disk reclaim or hardware run.
