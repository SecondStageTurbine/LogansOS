# Relay 612: Seat M's WM Super+G review

Review target: `claude/ot127-i1a-wm-grants` from `8720818e0` through `80b9c5df0`, plus the requested HMP byte follow-up. The fetched branch still points to `80b9c5df0`; no follow-up moving `HMP_SUPER_G` to `0xC2` is present.

RAG health check: `http://127.0.0.1:8404/health` was unavailable (connection refused); review used direct source inspection.

1. **FAIL — latch at every SAK take.** The normal pointer path calls `grants_request::note_sak` after `lock::note_sak`, so a same-take lock wins (`userland/neo-init/src/desktop_session.rs:9071-9076`, `7170-7182`). But `lock::arm` directly consumes the SAK latch at `userland/neo-init/src/desktop_session/lock.rs:124`, then only calls `lock::note_sak` at line 133. A pending Super+G at this probe is consumed without being latched for the grants request.

2. **PASS — lock precedence, next eligible loop turn, and unlock handling in the normal path.** The session loop holds a request while `arthur_turn` is false and takes it only when true (`userland/neo-init/src/desktop_session.rs:2425-2433`); `take` drops a request if locking has started (`:7216-7225`). At unlock, the code takes pending SAK bits before clearing the lock, drops G and carries the remaining bits (`userland/neo-init/src/desktop_session.rs:7185-7200`, `userland/neo-init/src/desktop_session/lock.rs:482-488`). The startup-probe gap in item 1 remains.

3. **PASS — `login_grants_owed` covers all three cases and asserts exactly two serves.** Its script requests grants with nothing owed, during the stalled owed reply, and at the lock screen (`tools/xtask/src/login_scenarios.rs:530-565`). The checker requires the served/dropped sequence and asserts `served == 2` (`tools/xtask/src/login_scenarios.rs:2141-2186`).

4. **PASS — feature off keeps the WM path gated.** `sak-grants` is an opt-in feature (`userland/neo-init/Cargo.toml:233-241`); the grants module and its pointer/loop hooks are behind `#[cfg(feature = "sak-grants")]` (`userland/neo-init/src/desktop_session.rs:7145-7146`, `2428-2432`, `9065-9076`). The test-only client tracking is gated to the relevant test features.

5. **FAIL — HMP byte is not unique as requested.** The fetched source still defines `HMP_SUPER_G` as `0xC0` at `tools/xtask/src/main.rs:19159-19160`. Relay 612 specifies moving it to `0xC2` because `0xC0`/`0xC1` are reserved by Seat D's browser branches. The requested follow-up commit is absent from the fetched branch.

6. **PASS — no existing test was weakened in the reviewed diff.** The change adds the `login_grants_owed` scenario and checks; existing scenario assertions remain, with only feature selection extended so the new scenario can build (`kernel/src/test_harness.rs:573-581`, `tools/xtask/src/login_scenarios.rs:920-926`). Static review only; I did not run tests.
