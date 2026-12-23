<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 1003 — secret-pages design revision 7

**Reviewer:** Chad. **Date:** 2026-12-13. **Verdict: the revised slot-based
contract matches the mechanism, but two surviving blanket claims contradict
it. Not ready for a build dispatch until those sentences are reconciled.**
No mechanism change is requested.

Reviewed exactly `fc67055aefd1681af3e2bdd169b59a2e22f46514`, the single commit
in `42cc741c0..fc67055ae` on `claude/ot131-secret-pages`; the fetched branch
tip is that commit. RETURN base: `1d7c395975e5b545d3600bc8c49a80d9f6d9b772`.
All note references below mean `docs/DESIGN-2026-12-13-secret-pages.md` at
the reviewed commit. Scope is relay 995's reporting-contract item only.

## Requested checks

1. **PASS — slot-based shutdown counts.** Note lines 289–301 make the
   exhaustive assertion about occupied slots, with a consistent locked
   snapshot. Lines 330–334 define `zeroed` as slots whose frame is zeroed
   and whose slot has not been returned, and explicitly exclude the one
   possible zeroed worker-local frame after the decrement and before free.
   Lines 227–231 replace the old exact-at-every-instant assertion with the
   two-lock gap and its slot interpretation. The worker tail at lines
   217–226 remains decrement, unlock, allocator return, uncharge.

2. **PASS for the explicit consequence; OPEN for the blanket summary.**
   Note lines 232–242 state that a permanent halt in that gap strands one
   zeroed, allocated, marked and charged frame, with no unsafe reuse, no
   report of it, and no promise of reclamation before power-off. This is
   the requested consequence. Lines 335–336 still contradict the resulting
   report in this case; see the exact sentence below.

3. **PASS for the new bound; OPEN for the old cost sentence.** Note lines
   237–239 explicitly allow 1025 backing frames with at most 1024 holding
   slots, and lines 280–283 repeat the one-frame exception. One worker
   processes one frame through its tail before popping another, so the
   extra frame cannot accumulate and never consumes ring capacity. The
   sentence at lines 263–264 still states the old bound; see below.

4. **PASS as a host-test specification.** Note lines 594–603 require the
   pre-free cutoff with F as the only secret frame and the expected line
   `mapped=0 retiring=0 queued=0 worker=0 zeroed=0 complete=yes`, while F is
   zeroed, allocated, marked and charged. They require the same line after
   return (charge still held) and after uncharge (account at baseline),
   and retain the failing decrement-after-free control because it counts
   an allocator-owned frame. This is the new contract's expected result,
   not an executable test result. The introductory wording at line 591
   needs the class-qualified reading described below.

## Sentences still claiming more than the mechanism gives

- **Note lines 263–264:** "Memory retained this way is bounded by the
  1024-page system cap and stays charged to its account."
  Concrete sequence: fill 1024 slots; the worker zeroes F and returns its
  slot at step 4, then pauses before free. A new allocation fills the
  returned slot. There are now 1025 allocated backing frames and 1024
  occupied slots. State the 1024-slot bound plus the one zeroed local here,
  or refer explicitly to the corrected bound at lines 237–239.

- **Note lines 335–336:** "When the worker doesn't answer, or K1 left
  survivors: the step reports `complete=no` (or `live>0`) and goes on."
  Concrete sequence: F is the only secret frame; zero it, return its slot,
  and halt the worker permanently before free. There are no mapped
  survivors. The cutoff reads all five counts as zero and prints
  `complete=yes`, even though the worker cannot answer. This is expressly
  permitted by lines 240–242 and 332–334. Qualify the non-answer case by
  remaining `retiring`, `queued` or unzeroed `worker` slots, and mention
  that a halt after the decrement does not prevent `complete=yes`.

Two additional wording notes, not independent mechanism failures:

- At lines 590–591, "the cutoff predicate is false whenever any frame is
  retiring, queued or with the worker" is correct only if "with the
  worker" means the unzeroed `worker` class, not physical possession.
  F remains physically with the worker in the explicitly passing pre-free
  leg at lines 594–597. Say "in the `retiring`, `queued` or `worker`
  class" to make the test requirement unambiguous.
- The historical revision-6 bullet at line 12 still calls the "real-free
  boundary" "one linearised step." Only the slot/count decrement is one
  queue-locked step; the allocator return is separate. Revision 7's
  opening and lines 227–231 supersede it explicitly, so this is not a
  separate blocker, but relabeling it as the slot-return boundary would
  avoid preserving the old implication.

## Evidence and limits

The unchanged prior-art table with licences and pinned dates (note lines
93–105) and concurrency pitfall table (623–634) are present. For this narrow
review, rechecked the relevant CP-60/CP-89 ordering against the RETURN base:
`kernel/src/mm/pmap.rs:972`/`:979` unlock before shootdown, `:1536` asserts
the root is not live outside the allocator lock, and `:985`/`:989` plus
`:1579`/`:1589` free before uncharge. The CP-89 entry in
`docs/concurrency-pitfalls.md:4118` describes that accounting discipline.
No new external prior-art audit was performed; the prior RETURN records
the earlier review. Nothing in this contract change alters those guards.

Ran fetch, dispatch and queue reads, prior-RETURN read, exact commit/range
and full design reads, diff inspection, targeted source/pitfall reads,
and RETURN whitespace, scope and public-content checks. Semantic search
was unavailable; used direct file reads. No build, QEMU, runtime test,
executable host model, close-gate or disk reclaim was run. The host-model
outcomes above are specified expectations, not observed executions.

Cleanup: removed nothing; created no throwaway checkout, worktree or build output.
