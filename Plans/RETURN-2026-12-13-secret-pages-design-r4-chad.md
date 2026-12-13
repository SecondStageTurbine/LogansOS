<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 980 — secret-pages design revision 4

**Reviewer:** Chad. **Date:** 2026-12-13. **Verdict: OPEN; not ready for a build dispatch.**

Reviewed `docs/DESIGN-2026-12-13-secret-pages.md` on
`claude/ot131-secret-pages`, exactly `3ec4eb0da..e1279a79b` (final commit
`e1279a79bd7306d84a441ed67330c91be4142a1f`). Main references below are pinned
to `e4b0e2fb4bf49772b185b9cfc8e102d77d4dad13`, the base of this RETURN.
This is a narrow design re-check, not an implementation certification.

## 1. Shutdown — ownership CLOSED; completion accounting OPEN

**Note §3.2b, lines 237–272; §3.2, lines 191–209.** The bitmap fallback is
removed. Shutdown writes no frame and takes no allocator lock. Leaf, removal
record, queue entry and worker retain exclusive ownership until zero and
`free_secret`. Pop and increment share the queue lock; decrement follows free
under that lock. This closes the empty-ring/active-worker hole. DRAINING is
set under that lock, rejects new secret maps with EAGAIN, and permits
retirement. The poll has a 250 ms deadline, yields between polls, and holds
no lock while waiting. A timed-out holder or live survivor retains ownership;
shutdown cannot seize its frame. Outer-deadline abandonment is acknowledged.

Main supports the need for these rules: `kernel/src/acpi/shutdown.rs:151`
starts the clean thread, `:156` checks its outer deadline, `:183` stops CPUs,
and `:364`/`:370` permit K1 survivors. Main's free at
`kernel/src/mm/frame.rs:509` does not scrub. The proposed secret path must
replace the direct frees at `kernel/src/mm/pmap.rs:985` and `:1579`.
**No specified shutdown path now frees or reuses a secret frame before its
zero.** The remaining problem is truthful completion, not premature reuse.

**Concrete missed-producer schedule:**

1. The kept caller or a K1 survivor removes secret F. Main's corresponding
   boundaries are `kernel/src/mm/pmap.rs:966` (clear), `:972` (unlock), and
   `:979` (shootdown). Pause immediately after shootdown, before the proposed
   queue push. F is unmapped, owned by the unmapping thread, and unzeroed.
2. Shutdown sets DRAINING and reads an empty ring and `in_flight=0` under
   the queue lock. No new mapping is needed in this schedule.
3. It reports `retired_left=0 live=1 complete=yes`. F is not live/mapped:
   it has already been removed. The worker cannot see F yet.
4. The producer subsequently pushes F, after the drain step has stopped;
   power-off can overtake its zero.

Lines 245–247 acknowledge this owner but do not count it. “Pushes before it
returns” does not order that push before another CPU's shutdown read, and
closing allocation admission does not close retirement admission. Even after
an initially truthful empty snapshot, a still-mapped survivor can retire a
page after the snapshot. Thus **the line can falsely claim completion for
the stated retired-frame scope**, although its narrower ring-only predicate
is accurate. The conditional power-off promise needs a defined cutoff.

Before build, specify retirement-producer accounting spanning removal through
push, with an atomic transfer into ring accounting, and a linearized reporting
cutoff. Either coordinate later retirement through the final drain or explicitly
limit the promise/log to the cutoff snapshot. Count mapped, retiring, queued
and worker-owned states consistently; do not label every non-ring/non-worker
frame “live.” Add the schedule above as a deterministic leg.

Also reconcile “not yet freed” (line 245) with “not yet zeroed” (line 257):
a worker paused after zero but before free is still counted. Snapshot the
system count and state transitions consistently. Otherwise a pause after
free/decrement but before §3.2's secret-count decrement can label an already
freed frame live. These are reporting issues within this same open item.

## 2. Test rendezvous — CLOSED; shutdown-test completion seam OPEN

**Note §4, lines 401–432, 459–467.** One `quarantine_insert(pfn, gen)` serves
secret completion and both ordinary free seams on main
(`kernel/src/mm/pmap.rs:985`, `:1579`). Completion is per expected PFN and
generation, release-published/acquire-observed. Unrecorded frames cannot
satisfy it. Run (a) expects only the secret PFN; (b)–(d) expect both and wait
for actual Pmap destruction. Timeout and missing quarantine entries fail.
This closes both relay-972 rendezvous schedules.

The stalled-worker leg now checks retained charges and slots while quarantine
owns frames, then releases quarantine through `free_secret`, then checks the
baseline. This matches main's free-before-uncharge ordering at
`kernel/src/mm/pmap.rs:985`/`:989` and `:1579`/`:1589`.

**The requested shutdown legs are present** at §4 lines 468–480: worker in
flight, held beyond deadline with untouched canary, K1 survivor, and map
refusal with retirement after DRAINING. Main's relevant seams are
`kernel/src/acpi/shutdown.rs:207`, `:364` and the unmap/free sites above.
For the untouched-canary leg, hold before zero, not merely somewhere before
free. The in-flight leg must observe waiting while the ring is empty.

**Concrete test-contract conflict:** arm quarantine, enqueue F, release the
worker inside the deadline, and let it zero F into quarantine. Withhold probe
release until after the shutdown step, as lines 468–469 prescribe. F has not
passed through `free_secret` (lines 405, 464–467), so §3.2b's decrement-after-free
has not occurred. The step cannot produce the required `complete=yes` at
lines 470–473. Decrementing on quarantine insertion instead changes the
defined completion condition and incorrectly classifies quarantined frames
as live under the current subtraction formula.

Before build, define a test-only zeroed/quarantined completion state and its
reporting semantics, or have a concurrent probe verify and release quarantine
before the successful drain finishes. Preserve charge/slot retention until
actual free. Specify how the held-unzeroed and still-live canaries are checked:
the zero-only quarantine probe cannot inspect frames that never entered it.
The test intent is sound, but this seam and item 1's producer leg remain open.

## 3. Search wording and stores — CLOSED

**Note §3.0, lines 84–123.** Re-ran all three stated `git grep` expressions
against pinned main and read the relevant writer bodies. The two original
searches locate writer functions; the added assignment search prints exactly:

| Main location | Store |
|---|---|
| `kernel/src/mm/pmap.rs:687` | Intermediate table publication |
| `kernel/src/mm/pmap.rs:700` | User data-leaf publication |
| `kernel/src/mm/pmap.rs:1063` | Same-frame protection rewrite |
| `kernel/src/mm/mod.rs:558` | Kernel MMIO intermediate table publication |

The constructor zeroes the root (`kernel/src/mm/pmap.rs:432`) and copies only
the kernel half (`:436`). Removal is `:785`. Kernel writers remain MMIO
(`kernel/src/mm/mod.rs:573`, `:575`), HHDM repair (`:311`), global reflagging
(`kernel/src/mm/paging.rs:107`, `:130`, `:151`), heap
(`kernel/src/mm/heap.rs:200`) and inference stack
(`kernel/src/mm/inference_stack.rs:102`). No additional user-data installer
was found. The revised claim correctly distinguishes locating functions from
printing every store.

## Evidence and limits

The required prior-art table with licences/dates (§2) and concurrency pitfall
table (§6) remain present. Their external-source claims are unchanged from
relay 972, whose RETURN records primary-source verification; this narrow
re-check does not claim a fresh external-source audit. The CP-37/CP-60
shootdown-before-free ordering is corroborated above; it is exactly why the
removal-to-push state must remain visible to shutdown accounting.

Ran fetch, exact-range diff, pinned source reads, the three searches, ledger
reference reads, and `git diff --check`. Semantic search was unavailable;
used direct reads. No build, QEMU, runtime test, close-gate, or disk reclaim
was run. All test conclusions concern specified contracts, not measured passes.

**Readiness:** revise the shutdown accounting/cutoff and quarantine completion
seam before a build dispatch. The unsafe fallback, original rendezvous bugs,
stalled-worker accounting mismatch, and literal search claim are closed.

Cleanup: removed nothing; created no throwaway checkout, worktree, or build output.
