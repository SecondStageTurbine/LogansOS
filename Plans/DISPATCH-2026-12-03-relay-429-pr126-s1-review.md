<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH: relay 429: #126 OT-61 S1 (Servo ScriptThread) cross-family review, Janus

MODEL: GPT-6-Luna
EFFORT: high

Why this model: contained userland code (one probe binary, one scenario, three vendored-crate patches). It adds no kernel code, no SMP-core change and no new syscall.

- PR: https://github.com/SecondStageTurbine/LogansOS/pull/126
- Branch under review: `claude/ot61-s1-script-thread` @ `e0c4f82b` (rebased on main `bfa23c8c`)
- Author: Seat D (Claude family), so this review is the cross-family check.
- Design: `docs/THINK-2026-12-02-ot61-s1-script-thread.md` (on main)
- RETURN: `Plans/RETURN-2026-12-03-pr126-review-janus.md`, pushed on branch `codex/pr126-review-janus`

```
WORKTREE: E:\AI Automation\workers\janus     (yours alone; never another coder's folder, never the repo root)
BRANCH:   codex/pr126-review-janus           (git fetch origin && git checkout -B codex/pr126-review-janus origin/main)
git fetch origin
git show origin/main:Plans/DISPATCH-2026-12-03-relay-429-pr126-s1-review.md
git show origin/main:docs/THINK-2026-12-02-ot61-s1-script-thread.md
git fetch origin claude/ot61-s1-script-thread
```

RAG (semantic code search) is available for this project. Use it for conceptual "where is X done?" questions; grep still wins for exact symbols. Health-check first: `Invoke-RestMethod http://127.0.0.1:8404/health`. If it's down, note that in your RETURN and use direct file reads; the PL manages the RAG. Example query: `$body=@{query='ScriptThread create host stub channels'; top_k=5}|ConvertTo-Json; Invoke-RestMethod -Uri http://127.0.0.1:8404/search -Method POST -Body $body -ContentType "application/json"`

Most of the 852 files are Servo 0.8.0 vendored sources. Review the first-party files and the patches, not the vendored crates' contents. Check only that the vendored trees match their upstream 0.8.0 release plus the named patches (item 6).

## Checklist

Answer each item pass/fail, with the enforcing `file:line`. Give a concrete input for any fail.

1. **The oracle is independent.** Check that the expected `outerHTML` string in `userland/script-closure-probe/src/script_page.rs` is a literal derived from the page source by HTML's serialization rules (THINK §4), not captured from a run or computed by the code under test. Check that the comparison is byte-for-byte and that a mismatch fails the scenario.
2. **All six checks are enforced.** Check that each of the six checks in the PR body's table produces a required line in the xtask scenario (`tools/xtask/src/main.rs`, `script_page_smoke`), and that a missing line fails the scenario. Check that check 6 includes the kernel's every-frame-returned check.
3. **Refusing stubs refuse.** For the resource, storage and image-cache stubs, check that none returns data or a working handle, and that the process keeps no network or file capability beyond the bundle (C2). Check that every resource request is logged.
4. **Unanswered messages can't pass silently.** For every script→constellation or namespace message that is "logged, not answered", check that a script-thread wait on it would show up as a failure (a timed-out check or scenario timeout) and not as a green run.
5. **Shutdown order.** Check that the host keeps every stub receiver alive for the whole run, and shuts down in this order: `ExitScriptThread`, join the script thread, `SystemFontServiceProxy::exit()`, then process exit. Check whether any other channel end is dropped early enough to make a thread panic.
6. **The vendored trees and patches.** Spot-check at least three vendored crates against the published 0.8.0 sources fetched raw (`git`/`curl`, never a summarizing fetch). Check that the three `servo-script*` patches change only what the PR body names (drop `intl`; `mozjs` pin 0.26.13→0.26.14) and that `VENDORED.md` labels the interim.
7. **The Weakened: line is accurate and complete.** Check that it names everything `intl`-off disables (Intl.*, toLocaleString, localeCompare) and that nothing else is weakened: no test, assert, timeout, budget or guard is loosened anywhere in the diff.
8. **Prior-art section.** Check that the PR body's constellation table and CP table are present and their claims hold. For the CP rows (CP-14, CP-58, CP-84, CP-85, CP-107, CP-111, proposed "channel shutdown order"): check that each "introduces / guards / leaves" claim and its discriminator are right at the cited lines. Check the license and source claims for the constellation reference (MPL-2.0, Servo 0.8.0, no constellation code copied or linked).
9. **Gate evidence.** Check that run 47086235602 (full tier) is green on exactly `e0c4f82b` and that `script_page_smoke` ran in a QEMU shard.

## Close condition

Commit `Plans/RETURN-2026-12-03-pr126-review-janus.md` (SPDX header first) and push branch `codex/pr126-review-janus`. A RETURN delivered only in chat doesn't count. Then run the tree-state audit for your worker folder (Dirty = 0, Unpushed = 0).

Disk reclaim: this is a review, and your persistent tree stays. `cargo clean` it if space is short; never delete it.
