<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 576-578: #191 (stacked landing batches) and OT-129 rung 2a (signed manifest and signer)

Read with `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md`, then fetch
the PR or branch in your section. RAG: `http://127.0.0.1:8404/health`; if it's down, note it. Answer pass/fail with
`file:line`, and a concrete input for any fail. Push your RETURN (docs-only: no close-gate run, no disk reclaim).

## Relay 576: #191, stacked landing batches (Janus, GPT-6.1-Sol, high)

MODEL: GPT-6.1-Sol, EFFORT: high. It changes how merge evidence is produced, so the rule that evidence equals a serial
landing's must hold exactly. Seat P's PR, head `375e36b93446368886e56d01066b52fa83ee9d40`. You reviewed #158 (relays 472
and 564); the same machinery. The PM approved the design: each PR's batch of one runs alone, on the assembled commit
of the PRs ahead of it; a red run voids and re-fires everything stacked on it.
BRANCH: `codex/pr191-review-janus`. RETURN: `Plans/RETURN-2026-12-06-pr191-review-janus.md`.

1. A stacked run's base must be exactly `batch-assemble(main, earlier members)`, checked to descend from main through
   them; a base that isn't (a typo, a feature branch, a reordered stack) is refused.
2. Before each landing push, `main` must equal that stacked run's base; otherwise the push is refused.
3. Each PR's evidence still comes from a run that holds only that PR on top of its base: no run holding a later PR is
   ever merge evidence.
4. A red run voids every run stacked on it, and the tooling can't land a voided run.
5. The host test of void-and-refire covers a red in the middle of a stack.
6. `CLAUDE.md`'s OT-58 text matches the code, and nothing else in the gate changed (no weakening).

## Relay 577: OT-129 rung 2a code review, the signed-manifest contract and the host signer (Jarvis, GPT-6.1-Sol, high)

MODEL: GPT-6.1-Sol, EFFORT: high. A signature verifier and its byte format. Seat Q's branches, stacked on #162 @
`922612e97`:
- `claude/ot129-pq-2a-manifest` @ `6c6bde0eb`, range `922612e97..6c6bde0eb` (4 commits);
- `claude/ot129-pq-2a-signer` @ `c6fc6c0a2`, range `6c6bde0eb..c6fc6c0a2` (1 commit, `tools/neo-sign`).
Design `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md`; evidence `Plans/RETURN-2026-12-05-seat-q-pq-2a-manifest.md`
(both on the branch). You reviewed rung 0b (relays 523 and 545).
BRANCH: `codex/pq2a-review-jarvis`. RETURN: `Plans/RETURN-2026-12-06-pq2a-review-jarvis.md`.

1. The manifest byte layout matches the THINK, and `tools/signed-manifest-tests/src/oracle.rs` is a hand-laid byte
   oracle independent of the writer and reader.
2. `verify.rs` checks every signature the contract requires (the hybrid pair) and fails closed on any missing,
   malformed or extra field; no length, count or offset is trusted before it is bounded.
3. The signer produces exactly what the verifier accepts, and refuses inputs the verifier would reject.
4. `curve25519-dalek`'s run-time backend selection: say what it means for this rung, and confirm it's pinned in 2b.
5. The stack and size of `signed-manifest-core` on the target aren't measured yet: say whether anything in the code
   makes them unbounded.

## Relay 578: OT-129 rung 2a security read (Dexter, DeepSeek, high)

Same branches and ranges as 577. You did rung 0b's security read (relay 524).
BRANCH: `codex/pq2a-security-dexter`. RETURN: `Plans/RETURN-2026-12-06-pq2a-security-dexter.md`.

1. No manifest that fails either signature is accepted, including by downgrade (one signature only, an old version,
   a different algorithm id).
2. Replay and rollback: what stops an older, validly signed manifest from being accepted; if the rung leaves that to
   2b, say so plainly.
3. Key handling in the signer: secret keys are never written outside their file, never logged, and zeroized after use.
4. The verifier has no panics, unbounded allocations or timing branches on secret data reachable from manifest bytes.
