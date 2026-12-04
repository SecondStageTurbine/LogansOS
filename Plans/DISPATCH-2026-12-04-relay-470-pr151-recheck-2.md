<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 470: Janus, #151 (OT-61 S3a), the second narrow re-check (2026-12-04)

**MODEL** GPT-6.1-Sol, **EFFORT** medium.
Why: it re-checks your own relay-461 finding, on a one-commit fix range.

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail.

- **Head:** `51c6cff4` on `claude/ot61-s3-render-loop`. **Fix range:** `f072b224..51c6cff4` (one commit; `f072b224`
  is the earlier head `fbe5a034` after a rebase). Full tier green on all 4 shards: run 47371481710.
- **Your last RETURN:** `Plans/RETURN-2026-12-04-pr151-recheck-janus.md`.
- **The PM's ruling on the thread-exit tail:** a join isn't available through the pool's API, and we don't patch
  the pool. The guarantee is stated as: every worker ran its exit handler; after it, a worker runs only the pool's
  own return path and holds nothing of the renderer, the GL context or the framebuffer.

**Items:**
- [ ] **The worker count is compared with the pool's size.** The size is recorded when the pool is built, and
  check 11 requires started == exited == that size, for both frames. Your schedule (a pool of 2, one worker
  started and exited, one not yet started) now fails the check. Say whether the recorded size can differ from the
  number of threads the pool really spawns.
- [ ] **The host test** (`tools/xtask/src/s3_teardown_tests.rs`) drives that schedule and fails check 11 on either
  frame. It tests the predicate the probe uses, not a copy that could drift.
- [ ] **The second half of the guarantee is backed by the code:** what the worker closure captures, and that after
  the exit handler the worker touches nothing of ours. Check the cited lines in the vendored pool source.
- [ ] **The wording** in the THINK's CP-111 row, the PR body and check 11's text says exactly the ruling above and
  no more.
- [ ] **Nothing weakened** in the fix range.

**RETURN:** `Plans/RETURN-2026-12-04-pr151-recheck-2-janus.md` on `codex/pr151-recheck-2-janus`
(`git fetch origin && git checkout -B codex/pr151-recheck-2-janus origin/main`).
