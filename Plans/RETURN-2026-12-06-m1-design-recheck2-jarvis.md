<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 610: OT-128 M1 revision 3 re-read (Jarvis)

**Verdict: OPEN as a build specification, on two narrow findings.** The usable-block floor, preparation outside
the lock, bounded claim, observation/claim barrier and MAX_ORDER integration requirements address the previous
objections. The supplied model still loses usable block shape on a floor refusal after splitting (F1), and the
three-consumer concurrency scenario cannot require its stated outcomes with its stated capacity (F2).

Reviewed `claude/ot128-m1-large-models`, **`a3d3b2c3..eb08ebe6`**, full head
`eb08ebe60facfe391fd7c4dfd89ad060762bc72f`. The diff changes only the NOTE and pure logic. All source citations
below refer to that head. **NOTE** = `docs/NOTE-2026-12-06-ot128-m1-large-models.md`;
**logic** = `kernel/src/ai/model_region_logic.rs`. CLOSED means sufficient as a design contract, not implemented
kernel behavior or completed QEMU/hardware evidence.

Read the named dispatch from fetched `origin/main` and relay 610 in `Plans/RELAY-QUEUE.md:449` at
`ce1ab6201595fe4f1eee468af284320d7b9e93d0`. The queue supplies this re-read's scope and delivery names; the dispatch
supplies the evidence and docs-only rules. Delivery branch: `codex/m1-design-recheck2-jarvis`.

| Requested item | Status | Section / evidence |
|---|---|---|
| BlockFloor counts usable blocks and covers bounded multi-victim migration | **CLOSED / PASS as a contract** | The design: (r3) The floor, NOTE `:107–119`; `Pool::supply`, logic `:143–171`; floor discriminator `:327–346` |
| Prepared transaction, allocation-free claim and O(tensors × MAX_ORDER) hold | **OPEN / FAIL on F1**; preparation and complexity mechanism CLOSED | The design: M1b (r3), NOTE `:84–106`; `Pool::claim`, logic `:190–228` |
| Barrier between observation and claim | **CLOSED / PASS for the two-load race; OPEN / FAIL on F2's ordinary-allocation setup** | Tests and gate: (r3) concurrency discriminator, NOTE `:176–189`; host race `:367–421` |
| MAX_ORDER 18: separate arithmetic base and owned start | **CLOSED / PASS as a contract** | The design: M1a' bootstrap trim, NOTE `:38–48` |
| Exact prefix free, live tail sentinel, orders 17/18 and both zone kinds | **CLOSED / PASS as a contract** | M1a' Exact free, NOTE `:49–55`; prefix/tail iterators, logic `:44–130`; coverage tests `:278–307` |
| MAX_TENSOR_BYTES and DMA paths stay at the legacy order | **CLOSED / PASS as a contract** | M1a' public ABI and other users, NOTE `:56–62`; feature-off orders `:32–35` |
| Updated gates and row-split fallback | **CLOSED / PASS as a contract** | M1a' gates and contiguity/fallback, NOTE `:63–71` |

## 1. CLOSED — usable-block reserve, bounded eviction demand and real heap ownership

`Pool::supply(order)` counts only blocks of that order or larger, weighted by how many order-sized blocks splitting
can supply (logic `:163–171`). Lower-order scattered pages contribute nothing. The committed
`the_floor_is_in_blocks_not_pages` test refuses relay 609's input and accepts it once a spare order-8 block exists
(logic `:330–345`). This closes the page-count counterexample.

NOTE `:113–119` now budgets a bounded round of victims, each no larger than the floor order, requires an actual
victim-count cap and early shortfall, and adds a separate page margin. That is an adequate bounded contract against
the existing loop retaining each migrated host copy (`kernel/src/ai/evict.rs:286–307`). The numerical floor, victim
cap and product-image derivation remain implementation evidence explicitly required by the NOTE. This floor is an
admission invariant; preserving it against subsequent unrelated allocation requires its own policy (see F2).

Allocating and retaining KV/fixed working buffers fallibly before claiming frames (NOTE `:120–124`) also closes the
two-load heap-space observation race. The reduced-heap staging fallback must fit or refuse fallibly.

## 2. OPEN — preparation and bounded hold close; a split floor refusal still needs cleanup

**Closed mechanisms:** fallible plan/ownership preparation, sorting before locking, iterator-based tail/prefix
decomposition, and no collection allocation/drop inside the hold (NOTE `:84–89`). Per-order counters remove the
free-list census; allocation searches/splits and the supply check each take O(MAX_ORDER) work per tensor. Deferring
tail return and coalescing rollback removes their linked-list searches from the claim hold (NOTE `:91–103`). This
establishes the stated asymptotic bound; the promised 4096-tensor adversarial TSC measurement remains required.

The new partial-fragmentation discriminator is effective: all seven committed tests pass; removing its
`pool.release(&plans[..claimed])` makes `a_partial_claim_is_released_exactly` fail (logic `:352–365`).

**F1 — the block that breaches the floor is returned by a raw push and omitted from deferred cleanup.**
`take_order` can split a larger block (logic `:174–187`). On the floor-failure branch, `claim` increments only the
requested order's counter and returns `index`, excluding this block (logic `:213–217`). Concrete input:

```text
Pool<19>: free[16] = 1; all other counters zero
plans = [exact_block(32768, 18)]       // one order-15 claim
floor = BlockFloor { order: 16, count: 1 }
claim => Err((BelowFloor, 0))
after the documented release(plans[..0]):
    free[15] = 2; free[16] = 0; supply(16) = 0
before: supply(16) = 1
```

No load was admitted and no pages are missing, yet the formerly usable 256 MiB block is gone from the order-16
list. A subsequent order-16 allocation now reports fragmentation. This is not just a difference in list ordering:
the allocator only splits on allocation (`kernel/src/mm/frame.rs:292–314`) and coalesces on ordinary free
(`:317–353`); two raw pushes do not restore the larger block. The caller is told it owns zero blocks to release.

Require the breached block to remain in the ownership/cleanup result too, then coalesce it outside the claim hold,
or preflight the counter effects before mutating the lists. Do not fix this by calling the existing searching
coalescer inside the bounded hold. Add a floor-failure-after-split discriminator that checks restored supply and
successful reallocation of the original order, plus the corresponding real-address case. The current floor test
takes an already matching order-18 block, so it cannot catch this split case (logic `:332–341`).

Also reconcile the superseded prose: NOTE M1a `:32–34` and M1b `:75–79` still say tails and rollback happen inside
the hold, while the explicit r3 rule `:95–99` defers both. This review interprets the marked r3 rule as intended.
The stale `Pool::take_all` reference at `:105` should name `Pool::claim`.

## 3. OPEN only on the concurrency setup — the barrier itself is now correct

**Closed:** NOTE `:176–181` places the broken control's barrier after observation and before claiming. The fixed
path waits before its single lock hold, never inside it. The committed host test genuinely runs two threads,
forces both broken observations before either claim, asserts two broken admissions and a breached floor, and
asserts one fixed admission with the floor preserved (logic `:373–419`). It closes the earlier after-header barrier
objection and does not wait while holding the model mutex.

**F2 — the NOTE also releases an ordinary allocation into a setup funded for only two blocks.** NOTE `:178–186`
explicitly includes that third consumer in the control, but still requires both broken loads admitted
deterministically. Two whole blocks plus one successful ordinary page cannot fit in two blocks: if the ordinary
request wins the barrier race, at least one broken load cannot claim its block. Its outcome is not specified.
If that ordinary consumer also participates in the fixed run, its required exactly-one-admission/floor outcome
has the following additional counterexamples. Start with the specified two free order-16 blocks, two order-16
load requests and a one-order-16 floor. Let the ordinary allocation successfully take just **one page**:

1. Ordinary allocation first: it splits one order-16 block. Only one order-16 block remains, so either load would
   consume the floor. The correct transaction refuses **both**, contradicting the required exactly-one outcome.
2. First load admitted before ordinary allocation: the ordinary page splits the sole remaining order-16 block.
   The floor is now breached. The second load cannot restore it.

These are permitted serial orders of the concurrent participants, reproduced using the pinned pool with an
ordinary order-0 claim and no load floor. That models today's ordinary allocator, which has no BlockFloor check
(`kernel/src/mm/frame.rs:539–543`). The broken build also cannot successfully own two whole blocks plus an extra
page from only two blocks. The committed host race has **only the two loads** (logic `:383–406`), so it does not
validate the NOTE's third consumer.

Keep the proven two-load discriminator as one phase. Give the ordinary-allocation phase separately funded space
and explicit expected outcomes, or explicitly protect/refuse that ordinary request at the reserve boundary.
Alternatively allow the invariant-preserving zero-admission outcome and test the resulting weaker contract.
Do not require exactly one admission from every schedule of the current three-consumer setup.

## 4. CLOSED — MAX_ORDER 18 integration requirements and fallback

**Bootstrap:** NOTE `:39–48` explicitly preserves a page-rounded owned start separately from the aligned-down
arithmetic base and tiles only owned pages. This reuses the admitted-zone construction
(`kernel/src/mm/module_reclaim_logic.rs:169–218`; `kernel/src/mm/frame.rs:576–587`). It closes the old
`[0x10000000, 0x30000000)` trim/assert counterexample without admitting pages outside the span. A scratch host check
of those actual helpers at order 18 passed that span, an unaligned byte span rounded inward, a span crossing the
1 GiB boundary and a one-page span: all blocks aligned, wholly owned and covering every retained page.

**Exact free:** NOTE `:49–55` requires retaining the exact frame count and freeing only the prefix. The pure
iterators cover the 3-page example and order-17/18 sizes without allocation (logic `:289–306`). The required QEMU
sentinel survives head drop and rollback; accounting and eventual full coalescing are checked in primary and
admitted zones, including a boundary tail. This supplies the missing real-address discriminator as a gate
requirement. It is not yet an implemented `HostTensorStorage::Drop`; today's whole-order drop at
`kernel/src/ai/tensor.rs:581` must be replaced for exact storage.

**Existing users:** NOTE `:56–62` separates `LEGACY_MAX_ORDER` from the model-loader maximum. Pinning the public
copy cap preserves early EINVAL for a 268,439,552-byte descriptor under `real-lm`, instead of expanding heap staging
when MAX_ORDER rises (`kernel/src/arch/x86_64/syscall.rs:1817–1834`). Pinning DMA-buffer and both arena entry points
keeps the existing bound on their rounded allocations and the DMA page-by-page drop hold
(`kernel/src/drivers/block/dma.rs:263–270`; `kernel/src/drivers/dma_arena.rs:118–124`;
`kernel/src/drivers/graphics_arena.rs:220–226`). Preserve both legacy configurations: order 16 with `real-lm`,
14 without it, as NOTE `:35` now says explicitly.

**Gates:** NOTE `:63–66` changes the hardcoded order-16 expectation to the effective maximum, preserves the
allocation/free/coalescing assertions, and requires a non-skipping order-18 case with sufficient RAM. This answers
the integration gap at `kernel/src/test_harness.rs:46269–46300`; an OOM-as-skip test is explicitly insufficient.

**Contiguity and fallback:** NOTE `:67–71` acknowledges that each original vocabulary matrix needs a free 1 GiB
block, independently of total free RAM, and permits a clean `Fragmented` refusal. A row half is 76,032 rows ×
3,808 Q8_0 bytes/row = **289,529,856 bytes = 70,686 pages**, requiring order 17 rather than 18. The arithmetic was
checked in the scratch host test. Row-chunked embedding and lm_head access are explicitly part of that fallback;
two physical blocks cannot silently substitute for today's single contiguous tensor view. Hardware contiguity
evidence and chunked-path parity remain acceptance work if this fallback is needed; order-17 fragmentation must
still refuse cleanly. This is adequate fallback direction, not proof that the current operators implement it.

## Prior closures and validation

The earlier file-length/version, kill-switch, pitfall-selection and full-byte QEMU-oracle closures remain unchanged
as design contracts (NOTE `:129–159`, `:166–175`, `:193–202`). No new mappings, shared model region or shootdown
protocol has been reintroduced.

RAG health at `127.0.0.1:8404` returned connection refused; used direct reads as the dispatch permits. Read the
full r3 NOTE and logic, the r2 RETURN, the exact diff and the cited allocator/caller code. With
`rustc --edition=2024 --test` on the pinned pure module: **7/7 pass**. In scratch files only, removing the release
made the committed partial-claim test fail. Three supplemental contract assertions fail on the pinned model:
F1's split/refusal restoration, and F2's ordinary-page-first and ordinary-page-after-first-load schedules.
The separate order-18 span-decomposition/row-half arithmetic check passes. These are host checks of the model
and existing layout helpers, not kernel execution or hardware acceptance.

Docs-only RETURN: no implementation changes, close-gate, QEMU, disk reclaim or hardware run.
