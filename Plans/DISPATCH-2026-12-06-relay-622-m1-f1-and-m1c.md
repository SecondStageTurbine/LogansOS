<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 622: OT-128 M1, your F1 re-check plus the M1c streamed load (Chad, GPT-6.1-Sol, high)

MODEL: GPT-6.1-Sol, EFFORT: high. Memory core again (the claim hold) plus the loader that feeds it.

BRANCH: `codex/m1-f1-m1c-chad` (`git fetch origin && git checkout -B codex/m1-f1-m1c-chad origin/main`).
RETURN: `Plans/RETURN-2026-12-06-m1-f1-m1c-chad.md`, pushed on that branch.

Read with `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relay-622-m1-f1-and-m1c.md`, then
`git fetch origin claude/ot128-m1-large-models`. Seat N's branch, head `8875688812faf04c4042e1030ebfef01272be21b`,
stacked on the head you reviewed in relay 614 (`eb63a40f8`, unchanged). Your relay-614 RETURN is
`Plans/RETURN-2026-12-06-m1ab-code-review-chad.md` on main; the design is
`docs/NOTE-2026-12-06-ot128-m1-large-models.md` (M1c and point 3). RAG: `http://127.0.0.1:8404/health`; if it's down,
note it and read the files.

Answer pass/fail (or closed/open) with `file:line`; a concrete input for any fail.

## Part A: F1 re-check, `eb63a40f8..93ea133ca` (3 files)

1. `claim_exact` pops through `pop_block_checked` / `allocate_block_checked`: a bad marker, or a zero counter on a
   non-empty list (a checked decrement in every build), returns `LoadRefusal::AllocatorFault{order}` with the list
   untouched, and no fault can come back after that order was changed (split halves pushed only on the way down).
2. After the hold, `claim_model_blocks` reports and stops outside the lock and frees nothing into the corrupt allocator.
3. The inherited assert is unchanged on every other path; feature off is unchanged.
4. The two QEMU cells (corrupt order-18 marker, zeroed order-18 counter) prove the lock was released, and the old
   asserting pop on the claim path fails them; your coverage note (a second admitted zone) is closed.

## Part B: M1c, `daa19eb90..8875688812` (the CI commit plus three M1c commits)

5. `len_snapshot` is taken once and an unknown length is an error, never zero; `validate_neom_tables` over the tables
   alone gives the same verdict as whole-file validation (header total_size equals the length, every non-weight
   region before the blob), and TABLE_CAP bounds the heap read.
6. Plans are prepared fallibly before the lock; weight reads run with interrupts on, each bounded by its block, and a
   count past the slice is refused.
7. Commit point: the generation is unchanged and a one-byte read at len returns EOF; any failure frees every claimed
   block outside global locks; a dedup hit drops the duplicate storage.
8. The fallback (no stable length, or tables after the weights) takes the whole-file path with its 2 GiB ceiling, and
   `effective_neom_cap()` is 64 GiB only inside the streamed loader.
9. `sys_model_load` and `neofs_model::load` keep the pinned-NeoFS check and recheck around the new path; no syscall
   ABI changes.
10. The `model_stream_load` scenario checks what it claims (every byte, exact frame growth and return, five refusals,
    race phases 1 and 2), and its two controls (split observe/claim, a read one page late) fail it. Name a plausible
    defect none of them would catch.
11. The CI commit adds clippy configurations only, and weakens nothing.
12. Locks and IRQs for M1c against the pitfall bank: reads unmasked on the loader thread (CP-64/74), rollback frees
    plain storage only (CP-91/111), nothing waits under FRAME_ALLOC.

One M1c follow-up sits just past this range, on `claude/ot128-m1d` (stacked on `887568881`): `dd875b695` makes the
streamed load's log line carry `bytes=`, which the `arthur_model_from_neofs` harness check needs (it failed with the
feature on while the kernel passed). Read that one-line commit with Part B; M1d itself (`463bf7aa8`) is a later review.

Not in this range: M1d (the cap under the switch, the harness loaders, the 2 GiB + 4096 boundary), M1e, the measured
floor (MODEL_LOAD_FLOOR is provisional), and the 0.5B logits kill-switch run.

The RETURN is docs-only: no close-gate run and no disk reclaim.
