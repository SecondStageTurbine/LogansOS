<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 609: OT-128 M1 revision 2 re-read (Jarvis)

**Verdict: OPEN as a build specification.** Streaming directly into tensor-owned storage closes the region,
publication, shootdown and lifetime objections. The physical admission transaction is the right mechanism. Remaining
issues are the reserve's usable shape, allocation-free transaction preparation, discriminating transaction tests,
and the consequences of raising `MAX_ORDER` for bootstrap and existing users.

Reviewed `claude/ot128-m1-large-models`, **`06ce8811..a3d3b2c3`**, whose full head is
`a3d3b2c34d0b6a70418405403bf1460c50842bc6`. The diff contains only the revised NOTE and
`kernel/src/ai/model_region_logic.rs`. All source line citations below refer to that head. **NOTE** means
`docs/NOTE-2026-12-06-ot128-m1-large-models.md`; **logic** means `kernel/src/ai/model_region_logic.rs`.
These are design verdicts, not claims that the unimplemented kernel loader has passed runtime validation.

Read the dispatch exactly as requested from `origin/main`, and relay 609 in `Plans/RELAY-QUEUE.md` at fetched main
`72b1c3000`. The queue supplies this relay's scope and delivery names; the dispatch supplies the evidence and
docs-only rules. Delivery branch: `codex/m1-design-recheck-jarvis`.

| Point | Status | NOTE section / enforcing or missing contract |
|---|---|---|
| 1. Reserve, reclaim, ownership and teardown | **OPEN / FAIL**, with region objections closed | The design: M1a/M1b, The floor, M1c, Ownership; `:27–80` |
| 2. Race-free physical admission | **OPEN / FAIL on discriminator**, transaction rule closed | M1b `:33–47`; Tests and gate: concurrency `:111–114` |
| 3. OpenFile length and version | **CLOSED / PASS as a contract** | The file's length and version `:64–75` |
| 4. Feature off equals today | **CLOSED / PASS as a contract** | M1d/M1e and The kill-switch `:84–94` |
| 5. Pitfall-class selection | **CLOSED / PASS for applicability** | No new mappings `:81–83`; Pitfall rows `:118–127` |
| 6. Multi-block corruption discriminator | **CLOSED / PASS as a gate specification** | Tests and gate: QEMU `:101–110` |
| 7. Raise MAX_ORDER to 18 safely | **OPEN / FAIL as a drop-in change** | M1a `:27–32`; What blocks a large model today `:19–22` |

## 1. OPEN — usable reclaim reserve and transaction preparation

**Closed:** the old two-rounded-block counterexample. `exact_block` retains exactly the requested pages and returns
the aligned tail (logic `:51–75`); `take_all` charges their checked sum (`:135–148`). The original input now costs
65,537 pages and leaves 65,536, as its test demonstrates (`:240–249`). There are no additional model mappings or
page-table allocations. Tensor ownership, including a minted tensor surviving Model destruction, is the correct
choice (NOTE Ownership `:76–80`); the existing HHDM slice interfaces support it (`kernel/src/ai/tensor.rs:538–546`).
Explicitly keeping I/O, reclaim, logging and blocking destruction outside `FRAME_ALLOC` closes the old proposed
mapping/reclaim reentry schedules (NOTE M1b/M1c `:42–44`, `:60–63`).

**Still open: a page-count floor does not guarantee the block needed by eviction.** NOTE The floor `:48–56`
reserves a number of frames, but `migrate_to_cpu` still requests a contiguous power-of-two block through
`allocate_zeroed` (`kernel/src/ai/tensor.rs:372`, `:485–490`). Concrete input to the revised pure model:

```text
free[18] = 1; free[0] = 262144; all other orders empty
take_all([262144], keep_free=262144, max_order=18) => success
remaining: 262144 scattered order-0 pages, no larger block
next CPU migration of a 1 MiB tensor needs order 8 => fragmentation refusal
```

The floor is numerically intact, yet even that migration cannot allocate. These order-0 pages can be separated by
live pages, so coalescing need not rescue it. This is not a new allocator-corruption claim; it disproves the floor's
stated reclaim guarantee. Also, an eviction round may migrate several victims, retaining each host copy
(`kernel/src/ai/evict.rs:286–307`), so budgeting only one maximum tensor needs an explicit bound on cumulative host
storage. Either reserve suitable blocks for the supported migration demand, change migration's storage contract,
or narrow the guarantee and specify the bounded refusal/fallback behavior. The constant's numerical value and
product-image derivation remain required evidence, as NOTE `:56` already acknowledges.

**Still open: the pure implementation cannot run verbatim under this lock.** NOTE M1b says to compute exact plans
inside the hold and names `Pool::take_all` as its model. That function allocates `plans`, clones the pool, allocates
an index vector and sorts it (logic `:133`, `:150–153`); each `exact_block` allocates a tail Vec (`:60–69`).
The heap allocator itself takes another IRQ-safe global lock (`kernel/src/mm/heap.rs:120–130`). Even one tensor
requiring a nonempty tail therefore violates the stated “only FRAME_ALLOC, no other allocation” contract; heap
exhaustion in an infallible Vec operation can also panic inside the hold. The module is currently host-only
(`tools/ai-ops-tests/src/lib.rs:47–48`), so this is a porting/specification gap, not an existing kernel call-path bug.
Require fallible plan/ownership/rollback storage preparation before locking, or an allocation-free bounded iterator
and preallocated records. No replacement/drop of heap-backed collections belongs in the transaction.

Finally, “bounded by tensor count” alone does not establish a short masked hold (NOTE `:45`, `:124`). A free-page
census walks every free-list node (`kernel/src/mm/frame.rs:369–380`); rollback coalescing searches linked lists
(`:264–285`, `:347–350`). A one-tensor load against many scattered free pages can scan far more than 4096 nodes.
Specify the additional bound or maintain suitable counts, and measure the worst supported transaction/rollback.
The separate heap check is a useful pool separation, but is not a reservation: two loads can both observe space
for one working set. Define serialization/reservation or fallible later allocation before using it to promise
successful inference after admission. The checked 7B arithmetic is not that concurrency proof (logic `:191–206`).

## 2. OPEN — atomic claiming is specified correctly; the proposed controls miss their bugs

**Closed:** NOTE M1b `:33–44` now joins the check and all claims under the same allocator lock used by ordinary
allocations (`kernel/src/mm/mod.rs:447–455`). Returning tails inside that hold and rolling back all earlier claims
on failure is the correct linearization rule. A loader-only advisory counter is no longer proposed.

**Open concurrency test:** NOTE `:111–114` pauses A after the header read, not after the budget observation. A
broken implementation with separate check and claim can pass this schedule:

```text
free=131072, floor=65536; A needs 65536 and pauses before checking
B checks then claims 32768; ordinary allocation claims 32768
A resumes, checks free=65536, refuses; floor remains intact
```

This exercises competing consumers, but never forces an allocation between A's check and claim. Put the control's
barrier at that window: A and B each observe 131072 and approve 65536, then both claim, leaving zero. Require the
control to fail deterministically; require the fixed transaction to serialize/reject the second claim. In the
fixed build, do not block waiting for the other test thread while holding the IRQ-off allocator lock.

**Open rollback coverage:** the current fragmentation case (logic `:253–266`) fails on its largest tensor first,
before acquiring anything. I removed `*self = before` at `:157` in a scratch copy: **all five committed tests still
passed**. A concrete discriminator is `Pool { free: [2, 0, 1] }`, tensor pages `[4, 2]`, floor 0, max order 2.
The first claim succeeds, the second fragments, and the pool must equal its original state. This supplemental test
passes the original and fails the no-rollback mutation. Add the equivalent real-block case, including failure after
returning a tail, and check accounting plus surviving allocations. Count-only pool restoration cannot prove the
physical allocator returns the right addresses or avoids tail double-free.

## 3. CLOSED — load-wide file version and bounded reads are now explicit

NOTE The file's length and version `:64–75` requires a fallible authoritative length, rejects unknown length for
this path, records the starting generation, checks total size and table ranges, and compares the final generation
with the saved one. The EOF probe and preserved pinned-NeoFS rechecks complete the stated contract. Same-handle
writers cannot evade a comparison against the saved generation merely by refreshing the handle's own generation
(`kernel/src/fs/mod.rs:423–437`, `:578–602`). Early EOF, oversized read counts and stale reads require full rollback
(NOTE M1c `:60–63`). This closes the earlier header-only and stale-handle design objections.

Implementation acceptance still needs the stated snapshot semantics, including mutation while sampling length,
same-handle mutation, and the final version check around the last source read/EOF probe. Reuse the saved-generation
principle in `validate_after_read` (`kernel/src/fs/mod.rs:546–575`); comparing only the refreshed handle is insufficient.
The plan's fallback for sources without a stable length/generation must keep its separate fixed ceiling. This is
approval of the contract, not evidence of an implemented `len_snapshot` or streamed parser.

## 4. CLOSED — cap, storage selection and heap policy share the switch

NOTE M1d/M1e `:84–90` explicitly gates the effective cap and heap shrink, covers the hint/parser/reader and harness
loaders, and requires off-policy equality for all source/tier combinations. The kill-switch `:92–94` retains the old
loader and ordinary rounded blocks. The previous 96-byte hint with `total_size=2147487744` must still be refused
with the feature off; small-model logits alone are no longer the only evidence.

Preserve the actual old MAX_ORDER selection when implementing “off”: **16 with `real-lm`, 14 without it**
(`kernel/src/mm/frame.rs:63–67`), rather than making 16 unconditional from the NOTE's model-context shorthand.
With the feature on, the fallback staging path in NOTE `:75` must also fit its selected heap or refuse fallibly;
the reduced no-staging heap does not itself provide capacity for that fallback's old ceiling.

## 5. CLOSED — class applicability follows the changed design

NOTE No new mappings and Pitfall rows (`:81–83`, `:118–127`) correctly retire the new shared-window exposure to
CP-4/5/8. HHDM access introduces no new mapping, page-table lifetime, target-mask or readiness protocol. CP-62's
boot-source lease/tombstone rules remain the existing source contract; the MAX_ORDER change still needs the
admitted-zone integration checks in point 7. CP-91/111 remain relevant to final drops and rollback, with storage
ownership and cleanup outside global locks explicitly required.

Adding CP-1/2/3, CP-60 and CP-64/74 is appropriate. This closes class selection, not all guards: point 1 identifies
the heap-lock and masked-duration gaps. Do not reintroduce a region, mapping publication or shootdown protocol to
solve problems that the new design has removed.

## 6. CLOSED — the replacement gate can detect misplaced tensor bytes

NOTE QEMU `:101–110` specifies independent `(tensor, offset)` expectations, comparison of **every byte of every
tensor**, exact frame-count checks, baseline restoration, read/fragmentation/version refusal cases and an
off-by-one-page read control. Swapping interior pages now fails the comparison; endpoint-only sampling is gone.
The test crosses 256 MiB and a non-power-of-two size. There is no new mapper to inspect or invalidate, so the old
requirements for a new VA window, preexisting Pmaps and remote stale translations are inapplicable.

Keep the broken-offset control compulsory and actually distinct at a page displacement; fixture generation and
expected-byte computation must not share the loader's offset calculation. A frame baseline alone does not prove
tail ownership/coalescing, so the real allocator checks in points 2 and 7 remain separate gate requirements.

## 7. OPEN — order 18 fits the buddy machinery, but raising the constant alone is unsafe

The vocabulary calculation is correct: `152064 * 3584 / 32 * 34 = 579059712` bytes, **141372 pages**, requiring
order 18. The new host test proves that sizing and tail coverage (logic `:285–293`). An exact block still requires
one initially available **1 GiB contiguous block**; returning its tail saves capacity, not the initial contiguity
requirement. Enough total RAM on the 32 GB target does not establish that such a block survives boot allocations.

The core representation supports 18: free-head arrays use `MAX_ORDER + 1`, sizes/counts use u64, the largest byte
shift is 30, marker tags can encode 18, and splitting/coalescing stop at MAX_ORDER (`kernel/src/mm/frame.rs:67`,
`:101–107`, `:292–350`, `:527–542`). Existing aligned zone bases preserve XOR alignment. Admitted zones already
align the arithmetic base downward while retaining a separate owned start, and decompose only the admitted span
(`kernel/src/mm/module_reclaim_logic.rs:169–180`; `kernel/src/mm/frame.rs:576–587`). Raising the order does not
authorize merging unrelated zones.

The following integration gaps remain:

1. **Bootstrap trim can discard all usable memory.** The primary zone aligns its *owned* start upward to a maximum
   block (`kernel/src/mm/frame.rs:142–156`). Concrete largest USABLE span `[0x10000000, 0x30000000)` (256–768 MiB):
   order 16 retains 512 MiB; order 18 rounds the start to `0x40000000`, beyond the end, and asserts. On larger
   machines it can discard nearly 1 GiB. Preserve the usable prefix with a correctly separate aligned arithmetic
   base/owned start and decomposition, or specify an explicit supported-memory/refusal policy before enabling this
   globally. Test unaligned and sub-1-GiB spans; do not infer safety from the 7B sizing KAT.
2. **Exact ownership needs an exact free implementation and counter proof.** Today's HostTensorStorage Drop frees
   its original order (`kernel/src/ai/tensor.rs:581`). NOTE Ownership `:76–80` correctly requires recording frames,
   but there is no exact-free implementation yet. For a 3-page head from order 2, page 3 is already returned: freeing
   order 2 would double-own it and subtract four pages instead of three. Decompose only the retained prefix into
   aligned blocks in its original zone. Verify a live sentinel allocated from the returned tail, drop/rollback of
   the head, counter conservation, then complete coalescing after the sentinel is freed. Exercise primary and
   admitted zones, including tails touching zone boundaries, at orders 17 and 18.
3. **Public tensor copy limits change too.** `MAX_TENSOR_BYTES` derives directly from MAX_ORDER
   (`kernel/src/arch/x86_64/syscall.rs:1832–1834`), so a valid U8 tensor-create descriptor of length `268439552`
   (256 MiB + 4096) changes from early EINVAL to attempting a full kernel-heap staging copy (`:3072–3086`).
   The copy is fallible (`:1822–1829`), so this is not an unchecked-write claim. Nevertheless it expands the public
   staging policy while M1 shrinks the heap. Explicitly retain a separate copy cap or approve/test the larger
   bound and refusal behavior; model-file streaming does not eliminate this Vec.
4. **Other block users and gates need coverage.** DMA buffers record their rounded page count and return pages
   individually, so no fixed order-16 representation breaks, but a new 1-GiB allocation can run 262144 frees
   inside one masked allocator hold (`kernel/src/drivers/block/dma.rs:74–89`, `:263–270`). DMA/graphics arenas
   derive their sizes from the requested order (`kernel/src/drivers/dma_arena.rs:118–129`,
   `kernel/src/drivers/graphics_arena.rs:220–231`); IOMMU tables use order 0 (`kernel/src/drivers/iommu/mod.rs:115`).
   Preserve caller bounds or establish acceptable duration for newly allowed large DMA blocks. The real-model
   gate allocates MAX_ORDER but then **requires `order == 16`** (`kernel/src/test_harness.rs:46269–46300`), which
   necessarily fails with 18. Update its conditional expectation without weakening its allocation/free/coalesce
   assertions and provision enough RAM. The generic `buddy_max_order` accepts OOM as a skip (`:14638–14647`), so
   it cannot be the order-18 allocation proof. Keep existing boot-module/reclaim coverage and add a non-skipping
   order-18 split/free/coalesce/accounting case under the switch.

## Validation and delivery

RAG health at `127.0.0.1:8404` returned connection refused; used direct reads as the dispatch permits. Read the full
revision-2 NOTE and pure module, the previous RETURN, and the cited allocator, tensor, VFS, eviction, heap and caller
code. Exact-symbol searches covered MAX_ORDER, block allocation/free and public tensor limits.

Compiled the pinned pure module directly with `rustc --edition=2024 --test`: **5/5 pass**. In temporary files only,
removed rollback: **5/5 still pass**. Added the partial-failure and unusable-floor examples above: original **7/7
pass**, rollback-disabled **6/7 pass**, failing precisely the new rollback assertion. The floor example confirms
that numeric success can leave no block for a 1 MiB migration. Reproduced the bootstrap trim arithmetic and the
after-header schedule that lets the broken separate-check/claim control pass. These are bounded host/model checks,
not a kernel/QEMU or hardware acceptance claim.

Docs-only RETURN; no implementation changes, close-gate, QEMU, disk reclaim or hardware run.
