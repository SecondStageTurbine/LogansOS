# RETURN 793 — landing-board

Reviewed exactly `fd2ce86ff` in `backup/landing-board` for the range `0ac95f9ee..fd2ce86ff` (one commit), as requested. The review branch was created from `origin/main` as `codex/landing-board-atlas`.

1. **PASS — REST GET only and no changes.** `scripts/landing-board.sh:12-13` states and implements the read-only boundary; the GitHub calls at `scripts/landing-board.sh:106-107`, `scripts/landing-board.sh:123-124`, and `scripts/landing-board.sh:141-142` are `gh api` calls with no write method, push, or fetch. The temporary files are cleaned up at `scripts/landing-board.sh:65-66`.

2. **PASS — exact-head and shard gating.** The runs query is constrained by `head_sha` at `scripts/landing-board.sh:106-107`. Only completed-successful jobs are counted at `scripts/landing-board.sh:119-124`, and `scripts/landing-board.sh:128-130` requires all eight distinct shard names before printing `green`; failed, cancelled, or skipped shards therefore cannot satisfy it. The jobs endpoint uses GitHub's default latest-attempt result, so an earlier successful rerun attempt is not counted for the current attempt. (The script does not spell out `filter=latest`.)

3. **FAIL — relay matching is too broad.** `scripts/landing-board.sh:79-93` scans the entire queue line for any lowercase hex token of at least seven characters, and `scripts/landing-board.sh:98-100` treats a prefix match as naming the head. A line naming the head only by branch can therefore false-match: for head `deadbeef...`, a queue line containing branch `deadbeef` is attributed to that head even though it names no commit. A range whose end is the head does match correctly; for example `0123abc..deadbeef` is found by the same scan. The matcher should restrict candidates to commit/range references rather than arbitrary line text.

4. **PASS — exit 2, no partial board, and PR paging.** PR pages advance while exactly 100 rows are returned at `scripts/landing-board.sh:138-150`. API failures exit 2 at `scripts/landing-board.sh:141-145` or through `full_tier` at `scripts/landing-board.sh:106-127` and `scripts/landing-board.sh:171`; output is held in the temporary board and emitted only at `scripts/landing-board.sh:159-175`, so no partial board is printed.

5. **PASS — canned host output is pinned.** `tools/xtask/src/landing_board_tests.rs:101-159` supplies canned PR/run/job/queue input and asserts the complete sorted board output, while `tools/xtask/src/landing_board_tests.rs:185-205` covers paging and `tools/xtask/src/landing_board_tests.rs:209-236` covers failed reads and empty output.

Tests/checks run:

- `bash -n <(git show fd2ce86ff:scripts/landing-board.sh)` — passed.
- `git diff --check` — passed.
- The targeted Rust host-test command could not start: materializing a temporary worktree failed with `sha1 file .../index.lock write error. Out of diskspace` because the filesystem had about 961 MiB free. No build or QEMU run was performed.
