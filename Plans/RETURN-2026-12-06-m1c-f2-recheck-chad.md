<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 632: M1c F2 re-check (Chad)

**Verdict: relay-622 F2 CLOSED. The `ea230104` order-gate change also passes this narrow re-check. No new open finding.**

Reviewed `887568881..7ca4e0b16` on `claude/ot128-m1-large-models`, pinned to
`7ca4e0b16`, and the single commit `ea230104056d63263bbf350e2449a91c79252481` on
`claude/ot128-m1d`. Citations refer to `7ca4e0b16` except the explicitly marked M1d
citations. Read the relay-622 dispatch and prior RETURN. Delivery uses relay 632's
explicit branch/file override: `codex/m1c-f2-recheck-chad` and this RETURN.

| Check | Verdict and evidence |
|---|---|
| Successful short reads and byte equality | **CLOSED.** `kernel/src/test_harness.rs:15233` caps each synthetic read at `READ_CHUNK` (`:15279`, 1 MiB). The successful load asserts reads ≥ Σ ceil(length / chunk), and more reads than tensors (`:15501`), then retains every-byte equality (`:15527`), exact frame growth (`:15508`) and return to baseline (`:15541`). Host execution observes **265 reads, minimum 263**, six tensors and **65,802 frames**. The counter includes the header/table reads, so its aggregate lower bound alone is not a per-tensor proof; the inode's unconditional chunk cap and successful exact-length load establish the short-read iterations. |
| Failure inside tensor 0, with rollback | **CLOSED.** The hook records the current `read_exact` destination's filled count and length before returning EIO (`kernel/src/ai/model_stream.rs:76`, `:318`). The cell sets its threshold within tensor 0 (`kernel/src/test_harness.rs:15575`), requires EIO and baseline frames through `expect_refused` (`:15297`, `:15315`), then asserts the recorded length equals tensor 0's length and `0 < done < length` (`:15587`). Host execution reports **135,266,304 / 268,447,801 bytes**, reproducing Seat N's result. With offset 4096 and threshold 134,227,996, 128 chunks leave the next read start below the threshold; after 129 chunks the next hook refuses. Tensor 0 is partly filled, and no later tensor read is needed to trigger this cell. This is an injected EIO before the next inode call, after successful short reads into that same tensor. |
| Previously invisible no-offset-advance mutation | **CLOSED.** Removing only the advancement at `kernel/src/ai/model_stream.rs:94` now fails the successful byte-equality cell at `kernel/src/test_harness.rs:15536`: **tensor 0 offset 1,048,576, got 0, want 1**, exit 101. Repeated source bytes fill the next destination chunk and are detected. The unchanged loader passes. |
| Truncation through a second writable OpenFile | **CLOSED.** The inode advertises READ and WRITE (`kernel/src/test_harness.rs:15218`). The cell opens a distinct OpenFile with those rights (`:15596`), and the pre-commit hook calls its `truncate` method and checks success (`:15604`, `:15610`). `kernel/src/fs/mod.rs:626` checks WRITE, regular-file type and current generation, truncates, then refreshes only that writer's generation. The original loader's handle remains stale. `expect_refused` requires Stale and baseline frames (`kernel/src/test_harness.rs:15616`). The host-adapted cell passes using the extracted OpenFile truncate/refresh methods. This remains a pre-commit truncation test; the separate EIO cell supplies the partial-tensor coverage. |
| 420-second scenario budget | **PASS; no oracle weakened.** The only xtask change is the name-specific timeout arm at `tools/xtask/src/main.rs:3210` (previous default 180 s at `:321`). It changes neither kernel assertions nor pass/fail parsing. The runner supplies that timeout at `:18410`, still returns an error on timeout (`:22501`), requires debug-success exit (`:22738`), and requires exactly one terminal PASS after BEGIN (`:26615`). The unchanged host scenario completes in **3.314 s**; the no-advance, offset and split controls fail in **0.710 s**, **0.708 s**, and **2.985 s** respectively. Those are host measurements, not TCG timings or proof that 420 s suffices on CI. The budget does not conceal these correctness failures. |
| M1d order-gate adjustment, `ea230104` | **PASS.** At that commit, `kernel/src/test_harness.rs:47166` allocates `LEGACY_MAX_ORDER`; the real-LM feature makes that 16 (`kernel/src/mm/frame.rs:65`). The gate separately asserts effective `MAX_ORDER == 18` with streaming, or 16 without, and allocated order 16 (`kernel/src/test_harness.rs:47193`). OOM still fails (`:47175`); primary-zone membership, exact 65,536-page growth, baseline restoration, free-block restoration and zero refused frees remain mandatory (`:47195`). Executing the extracted changed cell with real-LM enabled in both builds passes: **effective max 16 / allocated 16** off, **effective max 18 / allocated 16** on. A 768 MiB aligned host span deliberately offers no order-18 block. The broader-order sentinel coverage remains in `model_stream_blocks` at `7ca4e0b16:kernel/src/test_harness.rs:14889`, whose cell refuses rather than skips on OOM (`:14718`). This appropriately separates the model's required order from the allocator's effective ceiling. |

Host-adapted scenario/control results:

| Execution | Result |
|---|---|
| Pinned loader and updated scenario | **PASS**: every byte, exact frames/drop, all five refusal baselines, both race phases `admitted=1 refused=1 order16_left=1`; phase 2 has a successful ordinary allocation. |
| Omit file-offset advancement | **FAIL**, exit 101, `byte_mismatch`, tensor 0 offset 1048576. |
| Shipped one-page-late offset control | **FAIL**, exit 101, `byte_mismatch`, tensor 0 offset 0, got 167 want 0. |
| Shipped split-observe/claim control | **FAIL**, exit 101, `floor_breached`, phase 1 `admitted=2 refused=0 order16_left=0`. |

Validation used a new scratch copy of the relay-622 host adapter, replacing its loader and complete
synthetic-inode/scenario body from the pinned commit. It retains the actual frame allocator, exact-storage
constructor/Drop and validation modules, and extracts the OpenFile truncate/refresh methods for the new
writer path. Only a read-count print was added to the passing scenario. Linux threads/mutexes and virtual
backing substitute for scheduler/locks/HHDM; model/arena publication remains a minimal storage-owning
adapter. The separate order-gate probe executes the changed cell against the allocator with streaming
off and on. Scratch sources and logs are under `/tmp/chad-relay632` and are not committed.

RAG health returned connection refused; used direct pinned file reads. QEMU is unavailable here. No
QEMU/TCG run, kernel clippy run, real 0.5B logits run, full M1d review, close-gate run or disk reclaim
is claimed. This docs-only re-check closes the specific relay-622 coverage gap; it does not expand the
prior review's integration or fixture-topology claims. The M1d diagnostic still labels the allocated
order as `max_order=16` (`ea230104:kernel/src/test_harness.rs:47184`); the effective ceiling is checked
separately by the assertion, so that log field alone should not be read as the ceiling.
