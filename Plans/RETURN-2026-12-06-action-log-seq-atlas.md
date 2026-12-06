<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 573: action-log sequence exhaustion

Reviewed `claude/action-log-seq-exhausted` at `ce9944550` (including `aff19ae4a`), against the relay's four checks. RAG health at `127.0.0.1:8404/health` was unavailable.

1. **FAIL — sequence additions are not all checked.** `verify` uses `checked_add` and refuses a record at `u64::MAX`, preserving the prior head (`userland/action-log-core/src/lib.rs:283-292`). `Pending::push_at` also checks its increment and refuses to write at `u64::MAX` (`userland/neo-init/src/desktop_session/action_log.rs:171-198`). But after a successful append, `set_last` still does `next + 1` unchecked (`userland/neo-init/src/desktop_session/action_log.rs:63-72`).

2. **PASS — verifier head and window-manager refusal.** On exhaustion, `verify` sets `broken_at` and stops before updating `link`, `records`, or `len`, leaving the head at the last good record (`userland/action-log-core/src/lib.rs:283-294`). `append_inner` detects the broken tail and calls `pending.mark`; if that push cannot advance the sequence, it closes the file and returns false before writing (`userland/neo-init/src/desktop_session/action_log.rs:296-312`; `171-175`).

3. **PASS — 128-byte reproducer and `MAX - 1` leg.** The test constructs and asserts the 128-byte marker-plus-record case, checks the last-good head and `broken_at`, then verifies that the `MAX - 1` chain completes (`userland/action-log-core/src/tests.rs:313-357`). Ran `cargo test -p action-log-core verify_returns_on_a_log_whose_sequence_numbers_run_out`; it passed (1 test).

4. **FAIL — another sequence overflow remains.** `set_last` is reached after a successful append (`userland/neo-init/src/desktop_session/action_log.rs:351-352`) and adds one without checking (`:72`). Concrete input: an existing rotation marker with `seq = u64::MAX - 1` and no following records; appending its next record at `u64::MAX - 1` succeeds, leaving `pending.next == u64::MAX`, then `set_last` evaluates `u64::MAX + 1`. This panics with overflow checks and wraps in builds without them. The `MAX - 1` verifier leg in the new test does not exercise the window-manager tracker.
