<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: frame-audit re-check (relay 867)

Reviewed `claude/frame-audit-block-idle` at `ee393e8a5` for code and `5c7d5bc3f` for the note, against `4f5c2385d`. The branch tip matched the named note commit. Semantic search was unavailable; I read the source directly. No build, QEMU run, or test was run in this re-check.

## Item 1 — OPEN

The implementation closes the original identity hole: each buddy-backed `DmaBuffer` receives a monotonically increasing serial, and the mark is set before neo-init is spawned (`kernel/src/drivers/block/dma.rs:111-114, 304-322`; `kernel/src/main.rs:409-415`). A free increments `FREED_SINCE_MARK` only when that buffer's serial exceeds the mark (`kernel/src/drivers/block/dma.rs:378-383`). Thus freeing a pre-mark buffer cannot cancel a kept post-mark buffer. The mark and counts are global `SeqCst` atomics; the mark setter retries until running/started are stable, so CPUs share one mark (`dma.rs:308-320`). The frame read samples the live-since-mark value around `mm::frames_in_use()` and rejects it if a buffer change started or ran during the sample (`dma.rs:344-353`); the zero-live result is therefore paired with a frame count taken while those DMA frames were unchanged.

The note says the replacement case has no scenario (`Plans/NOTE-2026-12-13-frame-audit-and-writeback.md:123-124`). The dirty-exit host scenario covers a live request and completion wait, but not identity replacement; I found no unit test for this counter sequence. That coverage is not enough to exercise the reviewed edge case. Add a unit test with a pre-mark buffer live, allocate and keep a post-mark buffer, then drop the old buffer: assert the post-mark live count remains one and a quiet zero-live result is refused; drop the new buffer and assert zero is then accepted. This is the concrete input that needs coverage.

## Item 4 — CLOSED

The scenario sets the virtio completion hold before releasing writeback and waits until it observes an in-flight request (`kernel/src/test_harness.rs:2741-2769`). The driver checks that global hold in completion polling and leaves the completion pending (`kernel/src/drivers/block/virtio_blk.rs:1308-1312`; hold setter at `virtio_blk.rs:577-580`). On the audit's first non-quiet read, the callback clears the hold and explicitly handles the pending interrupt (`kernel/src/main.rs:1360-1365`; `test_harness.rs:2772-2779`). The request therefore cannot finish between detection and the audit's first read on one or several CPUs. The scenario rejects both the untouched `u64::MAX` sentinel and zero waiting passes (`test_harness.rs:6067-6071`). If the wait is removed, the held request still contributes frames above baseline and the audit assertion fails; if an implementation bypasses the wait but reports zero, the scenario fails explicitly.

## Item 8 — CLOSED

The note has a pitfall table covering the multi-counter read, identity/ABA, atomic ordering, locks, bounded waits and the test scenario (`Plans/NOTE-2026-12-13-frame-audit-and-writeback.md:157-172`). Its descriptions match the instrumentation and wait code (`kernel/src/drivers/block/dma.rs:60-73, 308-353`; `kernel/src/main.rs:1310-1378`). The sequence-lock survey records licenses, SHA-256 prefixes and a read date, explains the limited analogy, and says no code is taken or vendored (`NOTE-2026-12-13-frame-audit-and-writeback.md:174-190`). The cited upstream mechanisms match the descriptions: Linux retries on a changed sequence, crossbeam-utils stamps and validates optimistic reads with a writer lock bit, and Amanieu's `SeqLock` serializes writers. The note also discloses that source commit dates were unavailable; its stated source-read date is 2026-12-13.

## Item 9 — OPEN

The wait is bounded if the tick stops: it panics once `passes >= BLOCK_IDLE_BOUND_PASSES` (2,000,000,000), independently of the tick deadline (`kernel/src/main.rs:1313-1317, 1366-1378`). The expiry diagnostic does not name that pass bound: it prints the observed pass count but labels only the 3,000-tick bound (`main.rs:1366-1375`). With a stopped tick and a deliberately retained post-mark DMA buffer, expiry reports `... (2000000000 passes; bound 3000 ticks)`, without saying that the pass-count bound expired. Include the pass limit/name in the panic so this failure identifies its actual bound.

## Item 10 — CLOSED

The added serial field, counters, allocation/free tracking, and mark call are all `#[cfg(feature = "neo-test")]` (`kernel/src/drivers/block/dma.rs:38-53, 111-114, 137-145, 304-383`; `kernel/src/main.rs:414-415`). `frames_after_block_idle` and its caller are also test-feature gated; with `neo-test` absent, the final count remains the one direct `mm::frames_in_use()` read (`main.rs:545-556, 1338-1340`). The feature-absent kernel therefore has no added instrumentation or changed runtime path. This was checked from cfg/source, not by building both configurations.

Cleanup: no throwaway worktree or build output was created; no `cargo clean` was needed.
