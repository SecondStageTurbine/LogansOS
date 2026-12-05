# RETURN — #190 login_arthur_permission budget

Reviewed commit: `b1f76cb5cd6942ce1df640d4e9e4f3f4ddbdc917`

1. **PASS — only the named scenario's limit changes.** The shared 600-second arm retains the other login scenarios and ends at `tools/xtask/src/main.rs:3161`; `login_arthur_permission` has its own 900-second arm at `tools/xtask/src/main.rs:3162-3170`. The commit diff changes no other scenario budget.

2. **PASS — 900 seconds follows from the recorded timings.** The commit records about 449 seconds per boot on the main runner and a slow-runner last step at 590 seconds. 900 seconds is approximately 2 × 449 = 898 seconds and leaves margin over 590 seconds. The rationale is recorded in the code comment at `tools/xtask/src/main.rs:3163-3170` and the commit message.

3. **PASS — the raised-limit rule is recorded in the PR body.** PR #190 states that `login_arthur_permission` alone changes from 600 s to 900 s, that other login scenarios keep 600 s, and gives the 449 s / 590 s timing basis.

No test run was needed for this light, test-only budget review; no scenario assertions or steps changed.
