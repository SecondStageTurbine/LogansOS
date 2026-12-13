<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 2026-12-07 — seat P tooling2 — atlas

Reviewed the exact requested tips: `backup/landing-board` at `8cabab3b1` for
`fd2ce86ff..8cabab3b1` (read to tip), and `backup/unbanked-returns` at
`808e696b2` for `2d7c05fd8..808e696b2`.

## Results

1. **PASS.** The landing-board parser restricts matches to exact backtick SHA/range spans or SHA references after `at`, `tip`, `head`, or `commit` (`scripts/landing-board.sh:89-110`). The canned queue contains the branch/path/delimiter counterexamples (`tools/xtask/src/landing_board_tests.rs:101-150`), and the expected board proves the false match is absent while range ends still match (`tools/xtask/src/landing_board_tests.rs:157-175`).

2. **PASS.** The only remaining stated limit is handled as a branch-name exception: the PR branch and its leaf are excluded before head matching (`scripts/landing-board.sh:114-122`). The canned queue covers a bare hex word that is another branch name alone in backticks and the expected board leaves that relay unmatched (`tools/xtask/src/landing_board_tests.rs:136-150`, `tools/xtask/src/landing_board_tests.rs:161-166`). The jobs request also uses `filter=latest` (`scripts/landing-board.sh:145-146`), and the host fixture pins that URL (`tools/xtask/src/landing_board_tests.rs:36-45`).

3. **PASS.** The unbanked-returns script verifies refs locally, enumerates local remote-tracking refs, and has no fetch/push/network operation (`scripts/unbanked-returns.sh:68-79`, `scripts/unbanked-returns.sh:120-140`). It writes only a temporary directory cleaned by trap (`scripts/unbanked-returns.sh:110-111`) and the host test checks refs/status plus rejects network commands (`tools/xtask/src/unbanked_returns_tests.rs:199-229`).

4. **PASS.** Main's RETURN inventory is compared by path, so a path already on main is omitted by default; `--changed` emits it only when the blob differs (`scripts/unbanked-returns.sh:112-117`, `scripts/unbanked-returns.sh:136-139`). The host test pins both the default output and the reused-path `changed` output (`tools/xtask/src/unbanked_returns_tests.rs:124-170`).

5. **PASS.** The ignore parser accepts branch-plus-path and path-only forms, comments, and shell patterns (`scripts/unbanked-returns.sh:81-108`). The host test exercises both forms and the default ignore-file behavior (`tools/xtask/src/unbanked_returns_tests.rs:173-197`).

6. **PASS.** Host tests pin the complete sorted output, exit codes, empty output after banking, `--changed`, prefix selection, ignore behavior, and bad-argument behavior (`tools/xtask/src/unbanked_returns_tests.rs:124-230`). `cargo test -p xtask landing_board -- --nocapture`: 3 passed. `cargo test -p xtask unbanked_returns -- --nocapture`: 3 passed. No QEMU run was requested or performed.

Cleanup: removed the two temporary review worktrees created for this relay and pruned worktree metadata; their temporary build outputs were removed with them. No other worktrees or files were changed.
