<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 636: OT-128 M1d, M1e, M1h and the working-set design question (Chad, GPT-6.1-Sol, high)

MODEL: GPT-6.1-Sol, EFFORT: high. Kernel memory limits (the model size cap and heap tiers) plus a design read.

BRANCH: `codex/m1-d-e-h-chad` (`git fetch origin && git checkout -B codex/m1-d-e-h-chad origin/main`).
RETURN: `Plans/RETURN-2026-12-06-m1-d-e-h-chad.md`, pushed on that branch.

Read with `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relay-636-m1d-m1e-m1h-workingset.md`.
Branches: `claude/ot128-m1d` (`7ca4e0b16..59d081ecf`, on the M1a-M1c head you cleared in relay 632) and
`claude/ot128-m1h-neofs-cache-evict` (`07f0efcc9`, on main). Your relay-614, 622 and 632 RETURNs are on main. RAG:
`http://127.0.0.1:8404/health`; if it's down, note it and read the files.

Answer pass/fail (or closed/open) with `file:line`; a concrete input for any fail.

## Part A: M1d and M1e code, `7ca4e0b16..59d081ecf`

1. `01fb0bb09` M1d: `model_logic::neom_cap(streamed)` is the only size cap; it is exactly 2 GiB with the switch off.
   Every check uses it (`validate_neom_capped` in `Model::from_neom_bytes`, the size hint and whole-file reader, the
   streamed loader, the nine harness loaders through one helper with their failure reasons kept). The 2 GiB + 4096
   boundary test refuses off and admits on. No check still uses a literal.
2. `268594d9b` M1e: `heap_size_bytes_for_load(streamed, ..)` equals `heap_size_bytes_for_source` for all 32
   source/tier pairs with the switch off; on, each tier drops by exactly the model it was sized to stage; no tier
   grows; the const assert keeps tier order; the default heap is unchanged.
3. `ce11e23d3` and `c03918c25` are the commits you passed as `dd875b695` and `ea230104` (rebased); confirm unchanged.
4. `59d081ecf`: the diagnostic prints `max_order=<ceiling> alloc_order=16`, and the xtask needle expects 18 only when
   `NEO_TEST_EXTRA_FEATURES` names `model-stream-load`. Check the needle can't pass with the switch on and a 16 ceiling.
5. Feature off is today's kernel: name anything that differs with `model-stream-load` off.

## Part B: M1h, `claude/ot128-m1h-neofs-cache-evict` @ `07f0efcc9`

6. It adds `neofs-cache-evict` to `neo-test-arthur-neofs-model` only, matching the product image's cache; the
   scenario's assertions and fixture are unchanged, so nothing is weakened; the commit states the reason.

## Part C: design read, `docs/NOTE-2026-12-06-ot128-m1-working-set.md` on `claude/ot128-m1d`

7. Seat N finds the r3 premise wrong: the KV cache is buddy-block arena tensors allocated per generate call, not heap
   at admission (heap high water while loading the 0.5B is 6.4 MB). Check that finding against the code.
8. Option A (claim the KV blocks at the product context in the same transaction as the weights, held in the Model as a
   reserve the decode state takes) vs option B (check at admission, keep per-call allocation). Say which keeps
   admission honest (no load admitted that can't then decode at its context), what each does to the claim hold's
   bound and the refusal cells, and which you would build. Name a failure either option leaves open.

The RETURN is docs-only: no close-gate run and no disk reclaim.
