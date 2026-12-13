<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 862 — R3B overrun ordering

Reviewed exactly `1635ffcca..bc41fea72` on `claude/ot126-r3b-land` (one commit, `bc41fea72`), as requested. The semantic search service was unavailable; I read the changed implementation and fixture directly. No build, host test, or QEMU run was performed.

1. **CLOSED — ordering holds on the client read paths, including restart with staged frames; drain is bounded.** `userland/libneo/src/lib.rs:1853-1867` queries overruns before client sample reads. If an overrun is outstanding, it drains without processing/output, advances the reported count once, resets the decimator, and returns `EPIPE`. Otherwise it reads and processes samples at `:1869-1876`. The loop is capped at 64 reads (`:1860-1863`); the capture staging capacity is four 480-frame periods (40 ms), so this is enough to empty the pre-gap staging, even when START retained it. If an overrun occurs between query and read, the stream enters XRUN and has no post-gap samples until restarted, so any read before the next query can only return pre-gap data. The raw read API can bypass the client contract by design; the fixture uses it only to construct the restart case.

2. **CLOSED — the leg counts relative to its baseline; relay 845's earlier absolute-count concern was a misreading.** `Capture16k::open` initializes its per-instance reported count at `userland/libneo/src/lib.rs:1795-1799`; the changed 832 fixture snapshots `mic.overruns()` before its own two overruns and checks `base + 1` and `base + 2` at `userland/neo-init/src/main.rs:12031-12038`. Those assertions correctly account for the earlier fixture legs.

3. **CLOSED — the new leg distinguishes the prior client behavior.** `userland/neo-init/src/main.rs:12012-12025` snapshots the count, waits for XRUN, removes staged frames through raw reads, restarts, waits for a fresh 480-frame period, then requires the client's first read to be `EPIPE` and the count to advance. With the earlier client, that first read would instead return the now-staged fresh period as samples (the defect described in the fixture comment at `:12007-12011`); the seat's PR body reports the earlier read-first control failed at step 79. I did not rerun that control.

4. **CLOSED — saturation comment is accurate.** `userland/libneo/src/lib.rs:1848-1850` says the kernel count saturates at `i64::MAX` and events beyond the ceiling cannot be distinguished or reported individually. The kernel constant and saturating update are at `kernel/src/drivers/audio/abi_logic.rs:253-256`, with the overrun update at `:475-477` and capture query at `:777-784`.

5. **CLOSED — no unrelated changes in the named range.** The diff touches only `Plans/PR-BODY-2026-12-07-ot126-r3b.md`, `kernel/src/test_harness.rs`, `userland/libneo/src/lib.rs`, and `userland/neo-init/src/main.rs`; each change corresponds to the revised contract, its fixture/count update, or its documentation. `git diff --check` reported no whitespace errors. The required prior-art survey remains in the PR body at lines 25-32.

Removed both registered review worktrees after pushing the RETURN; no build output was created.
