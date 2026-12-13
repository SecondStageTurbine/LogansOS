# RETURN — relay 992 — mem_quota settle

Result: PASS

Reviewed `claude/mem-quota-settle` at `2fd4802478db84520635bef11101017de4d7d3a9`, the one commit in `872855fb3..2fd480247`. The review branch was based on `origin/main` at `92f45a05c`.

1. PASS — The diagnosis holds on main. `kernel/src/sched/process.rs:5127-5134` completes the process waiters and publishes `EXITED`; only afterwards does `:5135-5137` remove the process and `:5141-5145` release the last `Process`, whose `Pmap` drop returns its charged frames. This is the designed order: `complete_process_waiters` records and wakes the exit result before deregistration (`:4547-4582`), while `Process` documents that the `Pmap` drops on the last thread's reap (`:588-594`). The waiter-visible API promise on main is only that `sys_wait` returns the child's exit code (`kernel/src/arch/x86_64/syscall.rs:9218-9239`; `docs/ADR-007-process-termination-and-process-handles.md:105-109`); no main-tree promise says quota settlement has completed when `sys_wait` returns.

2. PASS — `userland/neo-init/src/main.rs:7499-7541` adds a bounded `SETTLE_READS` poll, and `:7543-7571` returns 701 for a failed `sys_mem_info`, 702 for an observed value below baseline, and 700 after all `1_000_000` reads without settlement. A persistent leak cannot be hidden by this bound: it never equals baseline and returns 700. A transient below-baseline value can be missed between two polls because this is sampling; whenever a poll observes it, 702 is returned. That limitation does not weaken the persistent-leak check or the kernel end check.

3. PASS — The strict kernel check is untouched. `kernel/src/test_harness.rs:4663-4687` still requires `root.used() == 0` and `root.underflows() == 0` before reporting the `mem_quota` pass, so the frames must come back without a refused release. The release logic remains strict at `kernel/src/mm/mem_account_logic.rs:153-177`.

4. PASS — The scenario's existing spawn, budget, neighbour, heap-growth, nested-limit, tensor, and wait legs remain unchanged in `userland/neo-init/src/main.rs:7521-7620`; the commit changes only the final account observation at `:7622-7629` and adds the polling/reporting helper at `:7499-7541`.

5. PASS — The new `sys_wait` documentation says the exit code can become available before memory is uncharged (`userland/libneo/src/lib.rs:1683-1685`). Backlog row B-26 states the same behavior and the short quota-refusal window for a parent that waits and allocates at once (`docs/BACKLOG.md:30`).

Tests/checks run:

- `cargo fmt --all -- --check` — passed.
- `cargo test -p xtask --lib` — passed.
- `git diff --check 872855fb3..2fd480247` — passed.
- QEMU/CI was not run by this relay. The forced-schedule result (old single read fails with the CI frame; polling passes) is Seat D's evidence, not mine.

Cleanup: removed the temporary review worktree and pruned its metadata; no build output remained to clean.
