<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 622: OT-128 M1 F1 re-check and M1c (Chad)

**Verdict: relay-614 F1 CLOSED; M1c FAIL on item 10's halfway-read coverage claim (F2 below).**
The checked claim, streamed loader, rollback, commit checks, fallback and CI additions pass source review.
The scenario exercises five refusals, but its named halfway failure occurs after the largest tensor has
been read completely. This is a test-coverage finding; no corresponding defect was found in the current
`read_exact` implementation.

Reviewed **`eb63a40f8..93ea133ca`** for Part A and **`daa19eb90..887568881`**, including the named CI
commit `daa19eb90` itself, for Part B. Pinned implementation head:
**`8875688812faf04c4042e1030ebfef01272be21b`** on `claude/ot128-m1-large-models`. The fetched branch has
advanced; that later work is excluded. All implementation `file:line` citations below refer to the pinned
head. Read the relay-614 RETURN, revision 4 of the design NOTE (M1c and point 3), and the relevant pitfall
bank entries. Delivery follows `Plans/DISPATCH-2026-12-06-relay-622-m1-f1-and-m1c.md` from fetched main.

| Dispatch item | Verdict | Evidence and conclusion |
|---|---|---|
| 1. Checked claim pop | **PASS** | `kernel/src/mm/frame.rs:432` checks a nonempty list's decrement with `checked_sub` in every build (`:437`), then checks its debug marker (`:445`), before changing either the marker, head or counter (`:448`). Either fault leaves that list untouched. Recursive allocation at `:462` propagates the higher-order fault before pushing any split half (`:470`, `:476`). `claim_exact` uses this path in the primary and every admitted zone (`:776`, `:781`) and maps the bad order to `LoadRefusal::AllocatorFault` (`:794`). A fault stops the search; it cannot be bypassed by trying another zone. Earlier successful plans remain owned and counted, as intended. |
| 2. Report after the hold; no corrupt-allocator cleanup | **PASS** | `kernel/src/mm/frame.rs:921` finishes `with_frame_alloc` before the fault diagnostic and stop (`:924`). The fault arm precedes both tail return and ordinary rollback (`:930`), so it frees none of the earlier claims into the corrupt allocator. The real wrapper drops FRAME_ALLOC and exits the reentry guard before returning (`kernel/src/mm/mod.rs:483`, `:490`). A host panic-hook probe with one earlier successful page claim reports `frame_alloc_held=false used=1`, followed by the intended fault panic. |
| 3. Other pop paths and feature off | **PASS** | The inherited asserting pop remains unchanged at `kernel/src/mm/frame.rs:301`, including its marker assertion (`:311`) and decrement (`:322`). Ordinary allocation and `allocate_exact` retain it (`:369`, `:706`); the new checked functions and call sites are gated by `model-stream-load` (`:431`, `:461`, `:759`). Part A changes no other production allocation path. Part B's whole-file validator calls the same shared logic with the original byte length and 2 GiB cap (`kernel/src/ai/model_logic.rs:361`); its added tables-only restriction runs only when requested (`:482`). |
| 4. Fault cells and second admitted zone | **PASS by source and host extraction; QEMU execution unverified** | Marker and zero-counter cells at `kernel/src/test_harness.rs:14907` and `:14922` call `claim_exact` through the lock, then acquire that lock again (`:14910`, `:14924`). They check the precise fault/count, restore the injected corruption, and check accounting and counter/list agreement (`:14935`). Restoring the old pop fails each cell independently. `kernel/src/mm/frame.rs:995` admits two zones; `kernel/src/test_harness.rs:14962` explicitly checks order-18 drop and rollback in zone 2, including its boundary, and order 17 in zone 1. Refusal snapshots now include zone 2 (`:14838`, `:14855`). The relay-614 second-slot coverage note is closed for the intended fixture topology. |
| 5. Length, tables-only validation, heap bound | **PASS** | `kernel/src/fs/mod.rs:547` validates the handle, type and READ right; `byte_len() == None` is `Unsupported`, never zero (`:555`). `kernel/src/ai/model_stream.rs:98` takes this snapshot once. Header `total_size` must equal that length (`kernel/src/ai/model_logic.rs:1143`); whole and tables-only paths share tensor, graph and range validation (`:395`). Tables-only additionally requires exactly the blob-offset prefix and every other declared region, including the schedule, to end before the blob (`:474`, `:482`). Weight ranges are checked numerically without reading weights (`:1318`). `TABLE_CAP` is 64 MiB (`kernel/src/ai/model_stream.rs:39`), checked before reserving/reading tables (`:115`). The equality statement applies to layouts streamable under that cap; valid tables after weights intentionally fall back. |
| 6. Preparation and bounded unmasked reads | **PASS** | The index, sorted plans, ownership slots, storage slots and per-tensor plans reserve fallibly before the claim (`kernel/src/ai/model_stream.rs:138`, `:145`). Sorting is in place (`:158`); no preparation is deferred into FRAME_ALLOC. Each destination length is the validated tensor length, rounded up by its exact plan (`:149`, `:218`), and each subsequent read receives only the remaining destination (`:79`). Zero progress and a count exceeding that slice return EIO (`:81`, `:87`); offset advancement is checked (`:91`). The syscall runs the complete loader inside `vfs_body_if_on` (`kernel/src/arch/x86_64/syscall.rs:3754`, `:7492`); NeoFS preload runs its caller on the interruptible inference stack (`kernel/src/boot_modules.rs:635`, `kernel/src/mm/inference_stack.rs:360`). No new worker handoff or lock spans the reads. |
| 7. Commit, rollback and dedup | **PASS** | `kernel/src/ai/model_stream.rs:265` requires the same generation and a one-byte read at the original length to return exactly zero (`:268`, `:275`). Every read/commit error takes exact-prefix cleanup (`:234`, `kernel/src/mm/frame.rs:952`) after the claim hold has ended. Storage adoption failure releases unadopted blocks and drops adopted storage (`kernel/src/ai/model_stream.rs:248`); model-construction errors release earlier arena keys and the remaining storage iterator (`kernel/src/ai/model.rs:242`, `:263`). A dedup hit retains the existing slot and returns with the duplicate storage still a local owned value, so it drops and frees its prefix (`:582`, `:591`; `kernel/src/ai/tensor.rs:642`). Dedup/arena guards have ended before that drop (`kernel/src/ai/sharing.rs:141`, `kernel/src/ai/arena.rs:377`). Model/dedup integration was source-reviewed, not executed by the loader adapter below. |
| 8. Fallback and cap scope | **PASS** | Unsupported length returns `NotStreamable` (`kernel/src/ai/model_stream.rs:100`); unsupported table layout returns it before claims (`:126`). Both callers fall through to `read_model_file` (`kernel/src/arch/x86_64/syscall.rs:3769`, `kernel/src/neofs_model.rs:127`). That existing path retains its 2 GiB hint and accumulated-read ceiling (`kernel/src/arch/x86_64/syscall.rs:3607`, `:3637`; `kernel/src/ai/model_logic.rs:1109`). The 64 GiB `effective_neom_cap` is confined to the feature-gated streamed-loader module (`kernel/src/ai/model_stream.rs:53`, `:103`; `kernel/src/ai/mod.rs:73`). |
| 9. Pinned NeoFS and syscall ABI | **PASS** | The syscall still checks the pin before entering either load path (`kernel/src/arch/x86_64/syscall.rs:3735`) and rechecks before publishing the streamed model (`:3760`). `neofs_model::load` does the same at `kernel/src/neofs_model.rs:109`, `:115`, retaining fallback recheck at `:130`. `recheck` compares the complete verified generation/hash value (`:84`). Handler number, user-copy validation, arguments, flags and model-handle installation are unchanged (`kernel/src/arch/x86_64/syscall.rs:1302`, `:3645`, `:3766`). |
| 10. Scenario and controls | **FAIL narrowly: F2, halfway failure is not exercised** | Every-byte comparison and exact aggregate frame growth/return are real assertions (`kernel/src/test_harness.rs:15493`, `:15506`, `:15525`). The five refusal checks compare errno and baseline (`:15290`), and both race phases require one admitted load and an intact floor (`:15440`, `:15451`, `:15593`). Phase 2 also requires its ordinary allocation outside the two funded load blocks (`:15457`). Both shipped controls fail the host-adapted scenario. However, the halfway hook at `:15560` cannot interrupt the synthetic inode's full-tensor read; details below. |
| 11. CI-only addition | **PASS** | `daa19eb90` changes only `.github/workflows/ci.yml`, adding comments and two clippy configurations. The final M1c commit adds the scenario configuration. All three final lines are at `.github/workflows/ci.yml:1588`; the existing blocking command, `-D warnings -A dead_code`, failure aggregation and nonzero exit remain intact (`:1597`, `:1602`). No configuration, warning policy or existing gate is removed or relaxed. |
| 12. Locks, IRQs and pitfalls | **PASS for the requested M1c read/rollback/claim invariants** | CP-64/74: the syscall's interrupt-enabling closure encloses the reads and build, and preload uses its existing interruptible stack, as in item 6. CP-91/111: read/commit rollback handles only address/plan slices and plain exact storage (`kernel/src/mm/frame.rs:952`, `kernel/src/ai/tensor.rs:642`), with no Pmap, mapping teardown, I/O or shootdown. No global lock encloses the production rollback calls. CP-1/2/3 and CP-60: the claim still holds only FRAME_ALLOC, returns errors and never waits; the test barrier is before the hold (`kernel/src/ai/model_stream.rs:177`, `:318`). Tail/rollback coalescing remains outside that claim hold. This is source evidence, not a new IRQ-latency or stack-watermark measurement. |

**F2 — the “read_failure_halfway” cell fails at the next tensor, not midway through a read.**

Location: `kernel/src/test_harness.rs:15560`, together with `kernel/src/ai/model_stream.rs:308` and
`kernel/src/test_harness.rs:15224`. The cell sets `FAIL_READ_AT = off0 + len0 / 2`. `before_read` only
compares the starting offset of an upcoming read. `GenInode::read_at` fills the entire requested slice
through `:15258`; it imposes no short-read bound. The loader requests the complete tensor in one call
(`kernel/src/ai/model_stream.rs:218`, `:225`).

Concrete input: the scenario's unchanged lengths at `kernel/src/test_harness.rs:15481`:
`[268447801, 1048577, 1, 100, 4096, 4097]`. Tensor 0 begins at file offset 4096. An instrumented host
execution of those exact functions reports:

```text
read_failure_probe offset=4096 requested=268447801 threshold=134227996
read_return_probe offset=4096 count=268447801
read_failure_probe offset=268451904 requested=1048577 threshold=134227996
model_stream_load refusal read_failure_halfway ok
```

Thus the test refuses and releases all claims, but only after all 268,447,801 bytes of tensor 0 have
been copied. It never proves cleanup after a partially filled tensor, nor a second iteration of
`read_exact` following a successful short read. Truncation also occurs at the explicit pre-commit hook;
that correctly tests the generation recheck, rather than an in-progress short read. Its hook calls the
shared inode's `truncate` directly (`kernel/src/test_harness.rs:15566`), rather than exercising a second
OpenFile's write-rights path.

Make the synthetic inode return bounded chunks, and assert that some bytes of the target tensor were
read but its full length was not reached before the injected failure. Keep the existing frame-baseline
assertion. A separate successful short-read load would also cover offset advancement.

**A plausible defect the scenario and its two controls do not catch:** omitting the file-offset advance
at `kernel/src/ai/model_stream.rs:91`. On a filesystem that legally returns short reads, later chunks
would repeat earlier file bytes. With the scenario's full reads, this change is invisible. Removing the
advance in the scratch loader still produced `PASS bytes=ok refusals=5 race_phases=2`; the table and pure
allocator tests are independent of that loop. The shipped offset control changes the initial tensor
offset and the split control changes admission, so their existing failure conditions do not distinguish
this defect. The current implementation advances the offset correctly.

**Validation and limits.** RAG health at `127.0.0.1:8404` returned connection refused; used direct pinned
file reads. QEMU is not installed in this environment. No QEMU run, close-gate run, disk reclaim, kernel
clippy execution, M1d/M1e test, measured-floor claim or 0.5B logits run is represented here.

Executed the pinned host validation module with `rustc --edition=2024 --test`: **21/21 PASS**, including
the three new tables-only tests. Executed the pinned pure region/transaction module: **10/10 PASS**.

Updated the relay-614 scratch host adapter to the pinned allocator, exact-storage constructor/Drop and
committed `run_model_stream_blocks` body. With a 5 GiB aligned usable span and the committed primary cut,
it passes **8 sentinel cells, 2 fault cells, 5 refusals**, with real intrusive list edits, second-slot
frees, accounting and coalescing. A build with debug assertions disabled also passes the zero-counter
cell and the remaining scenario. The marker test is deliberately debug-only, matching the marker's
existence. Restoring the old pop only on the claim path fails the marker cell at
`kernel/src/mm/frame.rs:311`; with that first cell skipped, it fails the counter cell by subtraction
overflow at `:322`. The wrapper panic probe retains its earlier successful page and reports outside
the host allocator mutex, as noted in item 2.

Fixture limitation: the second-slot sentinel relies on admitted zone 1 having no order-18 block. The
original relay-614 host adapter's larger, roughly 7.75 GiB single usable span leaves such blocks there,
so the ordinary primary/first-admitted preference makes `sentinel_cell(2, 18, ...)` fail
`block_not_in_zone` (`kernel/src/test_harness.rs:14738`) before testing slot 2. The narrower host topology
above exercises the intended cell. This is not a production routing defect; the committed scenario is
configured for an 8 GiB QEMU guest (`tools/xtask/src/main.rs:18494`), whose actual memmap was not measured
here. The scenario does not establish arbitrary-topology coverage.

For M1c, a second scratch host adapter executes the pinned streamed loader, validator, frame allocator,
exact-storage constructor/Drop, the OpenFile length/read/generation methods, and the committed synthetic
inode/scenario. Linux threads and mutexes substitute for the scheduler and kernel locks; virtual backing
substitutes for HHDM physical memory. Model/arena publication uses a minimal storage-owning adapter, so
this execution does **not** validate the real model constructor, dedup, pinned NeoFS, syscall entry,
interrupt masking, kernel stacks, ISR behavior or panic sink. Those integration paths were read directly.

| Host-adapted scenario/control | Observed result |
|---|---|
| Unchanged M1c loader/scenario | **PASS**: six tensors, every-byte equality, 65,802 exact frames, all five refusal baselines, both race phases `admitted=1 refused=1 order16_left=1`; phase 2's ordinary allocation is outside the funded blocks. |
| Shipped one-page-late control | **FAIL**, exit 101: tensor 0 byte 0 is 167 instead of 0, `byte_mismatch` (`kernel/src/test_harness.rs:15521`). |
| Shipped split-observe/claim control | **FAIL**, exit 101: phase 1 `admitted=2 refused=0 order16_left=0`, `floor_breached` (`kernel/src/test_harness.rs:15451`). |
| Split control with phase 1 omitted to reach phase 2 | **FAIL**, exit 101: phase 2 also admits both, leaves zero order-16 supply, and has a successful separately funded ordinary allocation. |
| Omitted short-read offset advancement | **PASS unexpectedly**, confirming the coverage gap above. |

Docs-only delivery on `codex/m1-f1-m1c-chad`. F1's repair is accepted; F2 remains open for a real
partial-read/failure discriminator.
