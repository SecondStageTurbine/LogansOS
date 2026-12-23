# RETURN — relay 922

Reviewed the named commits exactly, not the branch tips:

- (a) `backup/k0-netdial-holders` at `23d7b7c9a` (`177659586..23d7b7c9a`).
- (b) `backup/tcp-close-fin-build` at `9e95ff35d` (`473385952..9e95ff35d`).

## (a) `k0-netdial-holders`

1. **PASS — print-only.** `23d7b7c9a` adds the `sys_write` failure/marker paths at `userland/neo-init/src/main.rs:11350-11367` and the worker's role/failure prints at `userland/neo-worker/src/main.rs:3304-3329`. The existing result code remains returned at `userland/neo-init/src/main.rs:11353-11357`; no assertion, wait, ordering, or other return-code logic was changed. Both modules and all additions are inside their existing `netdial-holders-test`/`netdial-holders-control` gates (`userland/neo-init/src/main.rs:11326-11327`, `userland/neo-worker/src/main.rs:3301-3302`).

2. **PASS — xtask expectations.** The required summary/refusal lines remain exact (`tools/xtask/src/main.rs:27775-27787`), and xtask requires whole-line equality for required lines (`tools/xtask/src/main.rs:27789-27812`) plus only forbids `netdial_holders refused` on the control scenario (`tools/xtask/src/main.rs:26580-26595`). The new `at=`, `FAILED`, and `role=` lines cannot equal those required lines or contain the forbidden refusal text. The source summary constants still match (`tools/xtask/src/main.rs:35300-35318`).

3. **PASS — no lock/timing placement.** Init markers are emitted before the following scenario operations/waits (`userland/neo-init/src/main.rs:11456-11534`). `mark`/`say` only call `sys_write` and do not acquire a scenario lock (`userland/neo-init/src/main.rs:11361-11367`, `userland/neo-worker/src/main.rs:3310-3312`).

4. **FAIL — not every failure path prints before waiting.** Init has a marker before each named leg, but the worker's first blocking rendezvous is `sys_recv(CONTROL, &mut role)` at `userland/neo-worker/src/main.rs:3321-3325`; its failure print is after that wait. Further worker waits can return unprinted failures, including `sys_recv_grant`/`report` at `userland/neo-worker/src/main.rs:3359-3378` and donor `sys_recv` at `userland/neo-worker/src/main.rs:3383-3391`. Thus a worker stall/failure can occur without a preceding worker progress/failure line, even though the init-side leg markers identify the last init leg.

## (b) `tcp-close-fin-build`

1. **PASS — print-only.** `9e95ff35d` adds only `mark` and calls to it in `kernel/src/test_harness.rs:51945-51949` and `51955-52411`; no assertion, wait, ordering, or return-code code changed. The entire module remains under the scenario feature gates (`kernel/src/test_harness.rs:51509-51510`, `51525-51526`).

2. **PASS — xtask expectations.** The xtask checker requires the final exact summary line (`tools/xtask/src/main.rs:27288-27300`, `27559-27562`); each new line has the separate `[ kernel ] tcp_close_fin at=` form and cannot equal or alter that summary line. No checker forbids the new marker text.

3. **PASS — no lock/timing placement.** Every marker is before its leg's operations. In particular, `C6` precedes the tick/deadline loop (`kernel/src/test_harness.rs:52030-52041`), `C10` precedes its measured tick windows (`kernel/src/test_harness.rs:52195-52224`), and `C13/C14` and `C15/C16` precede their timing-sensitive bodies (`kernel/src/test_harness.rs:52301-52305`, `52337-52344`). No marker is inside a lock-held block; the lock acquisition in C8 begins after its marker (`kernel/src/test_harness.rs:52107-52123`).

4. **PASS — all legs are marked before they can wait.** The marker sequence covers C1, C1b, C2, C3, C4/C5, C6, C7, C7g, C8, C9, C9b, C9c, C10, C11, C12, C13/C14, C15/C16, and C15b/C17-C19/C20 (`kernel/src/test_harness.rs:51955-52411`).

## Runs

Ran `git diff --check` on both named ranges: pass. Ran `cargo test -p xtask netdial_holders_lines_match_neo_init --no-fail-fast`: the command passed, but the current xtask test binary reported 0 filtered tests. I did not run a build, QEMU, or scenario close-gate; no test result beyond the source/static checks above is claimed.

Cleanup: after pushing, `cargo clean` removed the build output created by the host check; no throwaway worktrees were made. The pre-existing unrelated untracked cache directory was left untouched.
