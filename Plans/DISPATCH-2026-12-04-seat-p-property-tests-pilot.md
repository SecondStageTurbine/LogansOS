<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH: Seat P — a property-based testing pilot on our decoders (backlog B-9) (2026-12-04)

**J.c. (2026-12-04)** sent `github.com/datadog-labs/ephyra` as something to learn from. It is a Rust
property-based testing library built so that coding agents write the generators, shrinkers and mutators, and the
library checks them; it steers generation by coverage and replays failures by seed.

**Why now:** three cross-family reviews today found decoders accepting input they should refuse (a path with `..`
in `APK1`, an undo record's bound applied to the wrong length, a failed read kept as an empty copy). Each was
found by a reviewer reading code. Generated inputs find this class before review does.

**This is a pilot, host-only: no kernel change and no QEMU gate.** It doesn't displace #158; answer its review
first when it returns.

**Branch:** `claude/b9-property-tests-pilot`, from `origin/main`.

## Read first (`git fetch origin && git show origin/main:<path>`)
- `CLAUDE.md`: the prior-art survey rule, the byte-oracle rule, "CI is a gate", the close-gate.
- `docs/BACKLOG.md`, row B-9.
- The targets: `userland/picker-core/src/lib.rs` and `undo.rs` (`APK1`, `AUN1`) on PR #138's branch
  `claude/ot125-a0a-actions-image-a`; `userland/arthur-view-core` (`AVM2`) and `userland/action-log-core`
  (`NAL1`) on `main`.
- Today's findings, as the bugs a property should have caught: `Plans/RETURN-2026-12-04-pr138-a0a-review-dexter.md`
  (F2, F3) and `Plans/RETURN-2026-12-04-pr138-recheck-dexter.md` (N1).

## Phase 1: the survey (in the PR body)
One row each for `ephyra`, `proptest`, `quickcheck`, `bolero` and `cargo-fuzz` (which we already use for the
decoder fuzz job): licence, last commit date and SHA, version and stability, `no_std` needs of the code under
test, how a failure is replayed, how it shrinks, what it adds to `Cargo.lock`, and whether it needs a nightly
toolchain or coverage instrumentation our CI doesn't have. `ephyra` says it is version 0.0.1, experimental, with
an API that isn't frozen: weigh that.

## Phase 2: the pilot, on `arthur-view-core` and `action-log-core` (both on `main`)
1. Write properties for each format: decode(encode(x)) == x for every valid x; decode never panics on any bytes;
   every accepted input re-encodes to the same bytes (no two encodings of one value); every field's bounds hold on
   whatever decode accepts.
2. Run them with the candidate you rank first, and with `ephyra` if it isn't first, so we see both on real code.
3. **Prove the method on a known bug:** check out the `APK1` decoder as it was at `c1333a09` (before the fix) in a
   scratch copy, and show whether a property finds the `..` acceptance, how fast, and what the shrunk input is.
   Report honestly if it doesn't find it.
4. Report anything the properties find on `main`. A real finding is its own small PR; don't fix it inside the
   pilot.
5. Keep the tests deterministic in CI: a fixed seed and a bounded number of cases in the host job, with a longer
   run as an opt-in command. A test that can fail by luck isn't a gate.

## Recommend
Which library we adopt, where the properties live (beside each crate's tests), what the standing rule would be
("every format with a byte oracle also has these four properties"), and its cost in CI time. The PM takes the
recommendation.

## Gate
Host tests, `fmt`, both clippies, SPDX, `scripts/worker-close-gate.sh`. State what `gate-plan` says; a new
dev-dependency touches `Cargo.lock`. Nothing weakened.

**Disk reclaim:** you work in a cloud session, so there's nothing to reclaim on J.c.'s disk.
