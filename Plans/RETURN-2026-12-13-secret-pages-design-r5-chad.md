<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 987 — secret-pages design revision 5

**Reviewer:** Chad. **Date:** 2026-12-13. **Verdict: accounting OPEN;
shutdown-test seam CLOSED. Not ready for a build dispatch.**

Reviewed the single commit `e1279a79b..9c0d41b71` on
`claude/ot131-secret-pages`, exactly
`9c0d41b71d1c5f652121e2d1f39e22f6bf5c4e83`. All main references below are
pinned to `b989a75dbb8393679663674b62c4dd0062b8ca48`, this RETURN's base.
Note references mean `docs/DESIGN-2026-12-13-secret-pages.md` at the reviewed
commit. This is the requested narrow docs-only re-check of relay 980.

## 1. Accounting — OPEN only at the actual-free boundary

**Closed portions: note §3.2b, lines 251–286.** The five classes are explicit;
`mapped` is derived from `total` minus retiring, queued, worker and zeroed in
one locked read. Reservation, retirement, push, pop and zero-completion
counter transfers are specified under the queue's leaf lock. Retirement is
raised before removal, once for a teardown batch; push transfers retiring−1
and queued+1 together. Worker means popped and unzeroed; zeroed counts as
done. DRAINING rejects reservations with EAGAIN while allowing retirement.
The poll reads retiring+queued+worker under that lock, has the 250 ms deadline,
and its last locked read is the cutoff. The line contains all five counts and
complete; complete=yes covers only retirement begun before that cutoff.
Later retirement is explicitly outside the promise, as the PM ruled.

The old missed-producer case is closed: after the clear at main
`kernel/src/mm/pmap.rs:785` (called at `:966`), unlock at `:972` and shootdown
at `:979`, a producer awaiting its push is now retiring=1. With no other
frames, the cutoff reads mapped=0 retiring=1 queued=0 worker=0 zeroed=0,
complete=no. Releasing it permits retiring→queued→worker→zeroed and a later
complete=yes. Main's shutdown insertion point is
`kernel/src/acpi/shutdown.rs:207`; survivors remain possible at `:364`/`:370`,
and CPU stop follows at `:183`. None requires chasing post-cutoff retirement.

**Removal coverage and failure paths:** I found no permitted secret-leaf
removal in the specified design that bypasses retiring. Range unmap and
published-prefix rollback use the normal release path (§3.1 lines 167–172,
§3.2 lines 212–221); replacement and single unmap refuse secret leaves.
Borrowed frames cannot be secret (§3.4). Main's common clear is
`kernel/src/mm/pmap.rs:785`; borrowed removal calls it at `:1304`, while
replacement publishes at `:700` and single unmap calls it at `:715`.

There is no demonstrated recoverable failure that must strand retiring:
range preflight is under the same inner guard (`pmap.rs:943`, `:948`–`:953`),
and must precede raising it. At the confirmed leaf, absent/huge exits have
already happened (`:756`, `:759`, `:767`); from frame capture at `:784` through
clear and return there is no fallible operation. Repeated checked addresses
at `:962`, `:977` and `:978` were validated by preflight. Queue capacity is
reserved, so push cannot fail. A panic is outside the completion promise.
Do not raise for an unchecked request before preflight during implementation.

Teardown is a read-only collection on main (`pmap.rs:1539`, `:1702`), not
literal PTE clearing. Interpret the batch rule at destruction of the
collected mappings: raise for the collected secret batch before page-table
storage is freed (`:1577`), then transfer to queued after shootdown (`:1573`).
Collection and the live-root assertion (`:1536`) can precede that raise;
there is no recoverable error return in this destructor. This is a build
placement note, not a second open finding.

**Still open: zeroed does not remain “zeroed and not yet freed.”** Note §3.2b
lines 263–268 explicitly puts zeroed−1 and total−1 **after `free_secret` and
the charge release**. But lines 259 and 287 define this class as owned until
slot return and not yet returned to the allocator. §3.2 lines 205–208 makes
free, charge release and slot return separate steps. Main's allocator returns
the frame at `kernel/src/mm/frame.rs:509`–`:512`; existing callers likewise
free before releasing charges (`pmap.rs:985`/`:989`, `:1579`/`:1589`).

Concrete accounting schedule, with one retired frame F:

1. The worker zeroes F and transfers worker=1 to zeroed=1 under the queue
   lock; total=1.
2. It calls free_secret, which returns F to the allocator, then pauses before
   charge release and the subsequent locked zeroed/total decrement.
3. Shutdown takes the queue lock for its cutoff: mapped=0 retiring=0 queued=0
   worker=0 zeroed=1 total=1, complete=yes.
4. F is already free, although the line says one zeroed-but-not-freed frame
   remains. The counter pair is internally consistent but its ownership
   classification is false. No reallocation is needed to demonstrate this.

This does **not** falsify the narrower complete=yes zeroing promise or show
reuse before zero. It fails the requested exact five-class/free accounting.
Specify one linearized actual-free/slot-return/zeroed-and-total transition,
including its lock order, so a queue-locked snapshot cannot land in this gap.
Do not fix it by acquiring FRAME_ALLOC under a lock still declared a leaf.
The host model should expose the actual allocator-return boundary and test
a cutoff there, rather than model the separated operations as one step.

## 2. Shutdown test — CLOSED as a specified test contract

**Note §4, lines 495–522 and 541–544.** Quarantine is explicitly test-only,
belongs to zeroed and counts as done. It retains the charge, slot and total
until real free, and release runs after the line. Thus withholding probe
release no longer prevents the successful drain line. Main free/charge seams
are `kernel/src/mm/pmap.rs:985`/`:989` and `:1579`/`:1589`; the test stop is
after the new step at `kernel/src/acpi/shutdown.rs:207` and before `:183`.

REGISTERED reads only the run's previously registered PFNs, returns only
all-zero (1), registered-canary-intact (2), or other (0), and refuses outsiders
with EPERM. It supplies the missing observation for frames outside quarantine;
neither it nor the quarantine probe returns bytes. The explicit legs cover:

- queued frames released to zeroed quarantine with complete=yes;
- a worker held after pop and before zero, both released within the deadline
  and held beyond it, including the empty-ring case;
- the missed producer after shootdown and before push, both held and released;
- a K1 survivor with mapped=1 and its registered canary intact;
- post-DRAINING map refusal while unmap still retires;
- the locked five-class sum after each leg, and a host model checking exclusive
  membership, transfers and the cutoff predicate.

These close relay 980's quarantine-completion and inaccessible-canary seams.
They are test requirements, not executed results. Item 1's production-free
boundary also applies when quarantine is eventually released; its missing
atomicity remains the single accounting blocker above.

## Evidence, limits and readiness

The required prior-art/licence/date table (§2) and concurrency pitfall table
(§6) remain present and unchanged. The prior RETURN records earlier external
verification; this narrow review did not repeat that external audit. The
relevant ordering claims agree with main's unlock-before-shootdown and
shootdown-before-free sequence (`pmap.rs:972`, `:979`, `:985`) and live-root
guard (`:1536`). The proposed free-boundary fix must retain the leaf-lock rule.
Editorial note: §3.2b line 288 still says `live>0`; the new schema calls it
`mapped`. The explicit cutoff contract governs; this is not another blocker.

Ran fetch, dispatch/queue and prior RETURN reads, exact one-commit diff,
pinned design/main source reads, pitfall-reference lookup, and diff whitespace
validation. Semantic search was unavailable; used direct reads. No build,
QEMU, runtime test, close-gate or disk reclaim was run.

**Readiness: not ready for a build dispatch.** Close the actual-free versus
zeroed/total snapshot gap; the cutoff, producer coverage and test seam close.

Cleanup: removed nothing; created no throwaway checkout, worktree or build output.
