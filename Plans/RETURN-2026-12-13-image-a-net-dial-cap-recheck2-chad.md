<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 850 — Image A net-dial-cap re-check

Reviewed the named commit `8d44578c2` in `claude/image-a-net-dial-cap` over
`1be47d733..8d44578c2`. The range is one commit and changes only
`tools/xtask/src/main.rs`.

- **Closed — CI capture reaches clippy:** `tools/xtask/src/main.rs:32690-32713`
  checks the single `product_features` capture, its `product-real-lm` entry,
  the loop's `features`, and clippy's `--features "${features}"`; it also
  checks one capture and only the entry-derived feature assignments. The
  workflow implementation is at `.github/workflows/ci.yml:1615-1651`.
- **Closed — close-gate passes exactly its capture:**
  `tools/xtask/src/main.rs:32715-32735` checks the one command line and the
  exact `$f` passed to clippy. The implementation is
  `scripts/worker-close-gate.sh:95-100`.
- **Closed — mismatch is rejected:** I mutated the close-gate command in a
  temporary review worktree to pass `desktop` instead of `$f`; the host test
  failed at `tools/xtask/src/main.rs:32728` with “the close-gate must pass the
  captured list itself to clippy”. I restored the worktree and confirmed it
  was clean.
- **Closed — host test:** `cargo test -p xtask product_clippy_reads_image_a_features`
  passed (`1 passed`). I did not run QEMU or the full close-gate.
- **Closed — no other change:** the reviewed range contains no file changes
  beyond `tools/xtask/src/main.rs`.

Cleanup: removed the throwaway review worktree and pruned its registration;
no other worktree or build output was removed.
