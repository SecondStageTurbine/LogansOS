<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 461: Janus, #151 (OT-61 S3a, the rendering loop), a narrow re-check of your relay-455 findings (2026-12-04)

**MODEL** GPT-6.1-Sol, **EFFORT** medium.
Why: it re-checks your own two findings, on a one-commit fix range.

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail.

- **Head:** `fbe5a034` on `claude/ot61-s3-render-loop`. **Fix range:** `9763aec7..fbe5a034`. Full tier green on all
  4 shards: run 47323907784.
- **Your last RETURN:** `Plans/RETURN-2026-12-04-pr151-s3a-review-janus.md`.

**Items:**
- [ ] **Shutdown is synchronous.** `draw()` calls `RenderApi::shut_down(true)` before `deinit`, then waits for the
  scene builder's loop and the render backend's loop to end, for both threads to drop the notifier and hooks, and
  for every worker-pool thread to exit. Give the line for each wait. Say what happens when the 5-second bound
  expires: it must fail the check, not continue as if shut down.
- [ ] **No thread outlives the frame.** After the waits, nothing WebRender started can still touch the renderer, the
  GL context or the framebuffer. Name any thread the counts don't cover.
- [ ] **Check 11 can fail:** it fails for either frame when any of the waits is missing. The exit check is now 12,
  and the scenario expects all 12 lines.
- [ ] **The pixel oracle is independent.** The expected red, blue and white pixels are byte literals in BGRA order,
  and no helper from the code under test builds them.
- [ ] **The pitfall row:** the THINK's CP-111 row and the PR body match what the code now does.
- [ ] **Nothing weakened** in the fix range: no test ignored, no assertion loosened, no budget raised.

**RETURN:** `Plans/RETURN-2026-12-04-pr151-recheck-janus.md` on `codex/pr151-recheck-janus`
(`git fetch origin && git checkout -B codex/pr151-recheck-janus origin/main`).
