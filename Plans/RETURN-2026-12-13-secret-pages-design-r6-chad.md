<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 995 — secret-pages design revision 6

**Reviewer:** Chad. **Date:** 2026-12-13. **Verdict: items 1, 3, 4, 5 and 6 CLOSED
as design requirements; item 2 OPEN for exact cutoff accounting. Not ready for
a build dispatch.** The old post-free overcount closes; the pre-free gap now
undercounts zeroed-but-not-freed frames. This is not reuse before zero and does
not falsify the narrower `complete=yes` promise.

Reviewed exactly `42cc741c0825792e03984c9b7f73fbc4a5cd138d`, the single commit
in `9c0d41b71..42cc741c0` on `claude/ot131-secret-pages`. All main references
below are pinned to `ecedee29b1861b6a4f8db4f369fd08dc838060fa`, this RETURN's
base. Note references mean `docs/DESIGN-2026-12-13-secret-pages.md` at the
reviewed commit. Scope is the requested narrow docs-only re-check of relay 987.

## 1. Old real-free boundary — CLOSED

Note §3.2 lines 215–224 and §3.2b lines 293–297 require zeroed−1, total−1
(slot return), and the per-process count decrement in one queue-locked section,
then unlock, free_secret, then charge release. Thus a cutoff after the allocator
return cannot still count this frame as zeroed: the decrement already happened.
The queue leaf lock is released before FRAME_ALLOC, which is released before
uncharge. Main's allocator lock scopes are `kernel/src/mm/mod.rs:484` and
`:495`; its real return is `kernel/src/mm/frame.rs:511`. Existing free-before-
uncharge order is `kernel/src/mm/pmap.rs:985`/`:989` and `:1579`/`:1589`.
No allocator-under-leaf acquisition is required by the revised ordering.

This closes the specific relay-987 schedule, not the stronger assertion at
note lines 222–223 that the count is exact at every instant.

## 2. Pre-free gap, cutoff and stopped worker — OPEN for accounting

The ownership facts in §3.2 lines 225–231 are sound under §3.4's token rule:
F has been zeroed after shootdown, has no user leaf or queue entry, its sole
token is worker-local, its bit remains set until free_secret, and its memory
charge remains held. Main's analogous removal/shootdown/free boundaries are
`kernel/src/mm/pmap.rs:785`, `:979`, `:985`; the allocator cannot reuse F before
`kernel/src/mm/frame.rs:511`. No safe installer can acquire F in this gap.
"Nothing can observe it" must mean no permitted user access/reuse, not absence
from physical ownership/accounting: the charge and allocator state still
represent it, and HHDM access is an explicit exception (§3.2b, §7).

**Concrete failing schedule (no failure or reallocation required):**

1. F is the only secret frame. The worker zeroes it, transfers worker to
   zeroed, and holds total=1, zeroed=1.
2. Step 4 decrements zeroed, total and the process count, then unlocks. Pause
   the worker before step 5. F remains allocated, marked, charged and zeroed.
3. Shutdown takes its last locked read at the new step after main
   `kernel/src/acpi/shutdown.rs:207`. It prints mapped=0 retiring=0 queued=0
   worker=0 zeroed=0 complete=yes.
4. There is actually one zeroed frame not returned to the allocator. The line
   at note §3.2b line 316 defines zeroed as that population, so zeroed=0 is
   false under its stated meaning. The sum equals total=0 only because total
   also stopped counting F. Line 274's exhaustive five-class assertion fails.

The table explicitly permits this gap (line 283), but that does not reconcile
the exhaustive assertion or the printed field's definition. `complete=yes`
remains true: F was zeroed. An internally consistent count of occupied slots
is not an exact count of all retained secret frames.

**If the worker stops here:** a temporary deschedule retains F in its local
and resumption frees it. A permanent halt strands one already-zeroed frame
and its charge; neither the ring nor five counters records it. Shutdown can
then reach CPU stop (`kernel/src/acpi/shutdown.rs:183`) without returning F.
No unsafe reuse follows, and reclamation before power-off is not promised.
The design calls the worker not killable (§3.2 line 211) and excludes panic/
power-loss completion (§3.2b lines 258–259, 329–332); main's panic halts at
`kernel/src/panic.rs:82`. A recoverable worker death/restart is not a supported
path or specified recovery mechanism. Do not invent such a path as a second
failure. Nevertheless, the existing design does not account for a permanently
stranded F in its five-count report, and its blanket non-answer description
at line 317 need not produce complete=no after step 4.

**Required resolution:** reconcile the reporting contract explicitly. Either
make the cutoff account for retained F through the real return without taking
FRAME_ALLOC under the leaf, or obtain acceptance of slot-based reporting that
explicitly excludes this bounded, zeroed local and change the exhaustive and
zeroed-but-not-freed claims accordingly. State the stopped-worker consequence
and test this exact pre-free cutoff. The PM's snapshot-at-cutoff ruling alone
does not change what the reported fields mean.

## 3. Early slot return and ring capacity — CLOSED

Note §3.2 lines 199–203, 211–231: one worker processes one frame through its
tail before popping another. At most one allocated frame is outside the slot
count. Returning its slot can admit one replacement before F's free, so up to
1025 backing frames can transiently exist, but at most 1024 retain reserved
slots. F never re-enters the ring; every future push still owns a reservation.
Hence ring capacity holds. Main separates actual free from later accounting
at `kernel/src/mm/pmap.rs:985`/`:989`; slots and actual allocator ownership
must likewise not be conflated. The older 1024-frame retained-memory wording
in §3.2/§3.2b needs this stated one-frame exception, not a larger ring.

## 4. Per-process count after zero — CLOSED

Note §3.1 lines 173–175 and §3.2 lines 215–216, 232–233 return the count only
after zero. A sibling cannot refill capacity consumed by pages still awaiting
zero, including retiring, queued and popped-unzeroed pages. It can refill
after step 4 while a zeroed F awaits free; that is consistent with this rule.
This feature count is distinct from the memory charge, which remains held
until free, matching main `kernel/src/mm/pmap.rs:987`/`:989` and `:1589`.

## 5. Retirement placement notes — CLOSED

Note §3.2b lines 287–292 now explicitly places range retirement after the
preflight under inner. Main `kernel/src/mm/pmap.rs:943`, `:948`–`:953` validates
before the removal at `:966`; the confirmed 4 KiB leaf's capture/clear at
`:784`/`:785` has no recoverable failure. Repeated address checks use the
already-validated range. The secret design excludes huge and borrowed leaves.

Teardown collects read-only (`kernel/src/mm/pmap.rs:1539`, `:1702`), raises
retiring for the collected secret batch before table storage is freed at
`:1577`, and transfers to queued after shootdown at `:1573`, outside the
allocator closure. This is the requested placement, not a claim that main's
destructor clears individual leaves. The live-root assertion remains at
`:1536`. No new recoverable failure between raise and transfer was identified.

## 6. Three-step host tail and negative control — CLOSED as a test specification

Note §4 lines 570–577 explicitly separates locked decrement, allocator return
and charge release, takes a cutoff at every boundary, and requires the
decrement-after-free control to fail. These correspond to the distinct main
seams `kernel/src/mm/frame.rs:511`, `kernel/src/mm/pmap.rs:985`/`:989`, and the
proposed queue decrement. The control exposes relay 987's overcount after
allocator return. No executable model is added by this docs-only commit and
none was run. Its new one-way predicate (counted zeroed frames are not freed)
does not establish the converse (every zeroed, unfreed frame is counted);
item 2's schedule must be checked against the final reporting definition.

## Evidence and readiness

The unchanged prior-art/licence/date table (§2) and concurrency pitfall table
(§6) are present. This narrow review checked the relevant ordering claims
against main: unlock before shootdown (`kernel/src/mm/pmap.rs:972`, `:979`),
live-root assertion outside allocator locking (`:1536`, `:1577`), and free
before charge release (`:985`, `:989`). The CP-60 and CP-89 entries remain in
`docs/concurrency-pitfalls.md:106` and `:135`. No fresh external prior-art audit
was performed; the prior RETURN records earlier verification.

Ran fetch, dispatch/queue/prior-RETURN reads, exact single-commit diff,
pinned source and design reads, pitfall lookup, and whitespace/scope checks.
Semantic search was unavailable; used direct reads. No build, QEMU, runtime
test, host model, close-gate or disk reclaim was run.

**Not ready for a build dispatch:** resolve item 2's reporting contract. The
old post-free schedule and the other five requested items close as specified.

Cleanup: removed nothing; created no throwaway checkout, worktree or build output.
