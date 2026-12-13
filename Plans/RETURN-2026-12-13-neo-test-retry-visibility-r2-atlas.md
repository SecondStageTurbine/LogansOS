# RETURN: relay 1004 — neo-test retry visibility r2

Reviewed `backup/neo-test-retry-visibility` at `2c4d7112e` (range `75d2afa09..2c4d7112e`; the rebased commits are `b1e7675b8` and `75d2afa09`), as dispatched. **The range is not clear for its PR:** check 1 remains open.

## 1. Host attach classification and visibility — OPEN

The named failure paths are recorded: serial connect, HMP monitor connect and read-timeout setup, QEMU launch/poll/output collection, accelerator helper launch/poll/early exit, TCP port reservation/address lookup, and QMP bind/connect wait. Evidence: [main.rs](../tools/xtask/src/main.rs#L19530), [main.rs](../tools/xtask/src/main.rs#L19745), [main.rs](../tools/xtask/src/main.rs#L20234), [main.rs](../tools/xtask/src/main.rs#L19277), [main.rs](../tools/xtask/src/main.rs#L23172), and [qmp.rs](../tools/xtask/src/qmp.rs#L48). The timeout monitor dump in `attempt_timeout_monitor_dump` is intentionally outside host-error recording; it is best-effort diagnostic work after timeout.

The closed-port test calls the real `connect_command_target`, with a serial log containing BEGIN, and asserts the failed connection plus recorded `HostAttach`; it then starts a fresh attempt and asserts the same timeout classifies `TimeoutAfterBegin` ([neo_test_retry_tests.rs](../tools/xtask/src/neo_test_retry_tests.rs#L559)).

Two gaps keep this open:

* `classify` returns `HostAttach` as soon as `host_error` is true, before examining a guest FAIL status or FAIL frame ([neo_test_retry.rs](../tools/xtask/src/neo_test_retry.rs#L111)). Concrete input: one attempt has a failed HMP connection (`host_error=true`), `serial=attempt1.log` contains `NEO_TEST/1 event=FAIL`, and QEMU ends with status 1 or a non-FAIL status. The expected guest-frame verdict is `GuestFailFrame`; the implementation returns `HostAttach`. This also means a recorded host error can hide a guest verdict in the same attempt.
* Additional attach/setup failures are not recorded: serial `set_read_timeout` ([main.rs](../tools/xtask/src/main.rs#L19546)), HMP `set_write_timeout` ([main.rs](../tools/xtask/src/main.rs#L19768)), and the accelerator helper not creating its socket within five seconds ([main.rs](../tools/xtask/src/main.rs#L20246)). These return errors without `host_error`/`record_host_error`.

The second test checks that each of the twelve message strings has a recording-helper string within the preceding 220 source characters; it does not execute each failure path or hold it to an observed recording call ([neo_test_retry_tests.rs](../tools/xtask/src/neo_test_retry_tests.rs#L621)). The implementations at the named sites were inspected directly.

## 2. Build failure classification — CLOSED

Both scenario artifact build entry points record failure at the returned build error ([main.rs](../tools/xtask/src/main.rs#L17370), [main.rs](../tools/xtask/src/main.rs#L17554)). `classify` checks `build_failed` before the last QEMU end, so a second-boot build failure after a successful first boot is `Build` ([neo_test_retry.rs](../tools/xtask/src/neo_test_retry.rs#L116)). `begin_attempt` clears `BUILD_FAILED` and the other per-attempt facts before the next try ([neo_test_retry.rs](../tools/xtask/src/neo_test_retry.rs#L181)). The regression test models a passed boot, recorded build error, and clean next attempt ([neo_test_retry_tests.rs](../tools/xtask/src/neo_test_retry_tests.rs#L654)).

## 3. Final error wording — CLOSED

The Arthur-memory retry wrapper sets `bare_last_error: true`, preserving the final attempt’s own error ([main.rs](../tools/xtask/src/main.rs#L15651)); the test verifies it returns `e3` unchanged ([neo_test_retry_tests.rs](../tools/xtask/src/neo_test_retry_tests.rs#L699)). The other four retry wrappers use the default `bare_last_error: false`, retaining the last-plus-previous wording.

## Verification

Inspected the two commits and the CI workflow change in `.github/workflows/ci.yml` (the retried-pass log collection and upload steps, plus their shell-fixture test). I did not run tests or QEMU.

Removed: none; no throwaway checkout/worktree or build output was created.
