<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Secret pages: the intermittent `secret_pages` failure, diagnosed

**Seat:** R. **Branch:** `claude/ot131-secret-pages-build`. **Date:** 2026-12-23, during J.c.'s one build hour.
**Symptom (as of `b4569d5e3`):** in local QEMU runs of the `secret_pages` scenario, two of four attempts read a
quarantined frame as non-zero (once in L5, once in L7), and two hung in L8 until QEMU's timeout. A later set of runs
hung in L8 every time. L1–L7 passed otherwise.

## Root cause: the test's run record outlived its leg

It's a bug in the **test harness**, not in the mechanism.

- `secret::test::RUN` holds the current leg's expected PFNs. The worker (`quarantine_secret`) and the ordinary free
  paths (`quarantine_ordinary`) quarantine any frame whose PFN is in that record, instead of freeing it.
- `release_quarantine` freed the quarantined frames back to the allocator **but left `RUN` set**. The record lived
  until the next leg's `begin_run`, and L8 has no `begin_run`.
- The allocator hands a just-freed frame straight back. In L8 the first secret page reused L7's frame. The worker
  zeroed it, matched it to the stale run-7 record and quarantined it. Nothing releases a quarantine in L8, so the
  snapshot stayed at `zeroed: 1` and the drain never completed.
- The non-zero reads come from the same thing on the ordinary path. A frame freed between one leg's release and the
  next leg's `begin_run` could be captured by the old record, and `probe_zero` matched the ordinary list **by PFN
  alone, without the generation**. Whether that happens depends on which frames the allocator reuses, which is why it
  was intermittent.

**The evidence** (a diagnostic line printed for each quarantine, which run caught the frame):

```
[ secret-pages ] L8 map_secret returned: snapshot=Snapshot { ..., queued: 3, ... }
[ secret-pages ] quarantine: pfn=0x17166 matched run gen=7
[ secret-pages ] timed out waiting for L8 drain: Snapshot { ..., zeroed: 1 } pushes=73 zeroed=73
```

L8 starts no run, so any match there is stale; `gen=7` names the leg the record was left over from.

## The fix (`f1b5ef418`, plus a guard)

- `release_quarantine` clears `RUN` **before** it frees anything, so a frame it hands back can't be caught by the run
  that just ended.
- The ordinary-control quarantine records its generation, and `probe_zero` matches it only for the current run.
- **A permanent guard:** `begin_run` asserts that the previous run was released. A future leg that forgets to release
  fails at once and says why; it can't leave a record behind.
- The mechanism (`pmap.rs`, the worker, the slots) is unchanged.

## The falsification test, and its result

**Claim:** the stale record is the whole cause. **The test:** put the bug back alone, by removing the one line
`*RUN.lock() = None;` from `release_quarantine`, with everything else unchanged. If the claim is right, L8 hangs again
and the diagnostic shows a match from an earlier generation. If L8 passed, or hung with no stale match, the claim
would be wrong.

**Result:** L8 hung again with `quarantine: pfn=0x1716f matched run gen=7`. The line was restored.

**After the fix:** 15 local runs passed, each on its first attempt with no retry: 3 right after the fix, then 8 on
one CPU and 4 with `NEO_SMP=4` (four CPUs, confirmed in the log) with the guard in. The only probe lines left are the
expected ones: L6's ordinary control (stale bytes on purpose) and L7's queued frame (canary intact).

## What this rules out, and what it doesn't

- **Not needed to explain either symptom:** my earlier suspicion (a free while still quarantined in the mechanism,
  a double free, allocator corruption). The hang comes and goes with one test-harness line alone, and 15 clean runs
  showed no sign of the others. That's evidence against them, not a proof they can't happen.
- **Not shown:** the runs are local QEMU (TCG) only. No quick-tier or full-tier CI run was made this hour (the rules
  for the hour). The scenario's remaining legs (the after-mark window, the shutdown drain, the ACK latency, user
  processes) are still unbuilt and unrun.

## Next

The held build work, unchanged: those legs, the probe syscalls `0xF0E`/`0xF0F`, a host test for `move_out`, the §3.0
search re-run, the ledger note, the PR-body draft with the pitfall table, the close-gate, and a check that image A
still matches `main`.
