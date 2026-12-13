<!-- SPDX-License-Identifier: CC-BY-4.0 -->
<!-- PR body draft, Seat P, 2026-12-13. Not a PR: the body to use when the PM says to open it. Opens after the
     syscall-closure PR has landed; its first commits are that PR's. -->
# xtask + libneo: a syscall must accept the kind of handle a scenario gives it

Design and limits: `Plans/NOTE-2026-12-13-syscall-kind-check.md`. Builds on the syscall-closure check.

## Why

The K1 defect: a scenario closed a dial capability with `SYS_CLOSE` on a kernel whose `SYS_CLOSE` refused that kind
of handle. The syscall was compiled, so the closure check passed; the call failed at run time.

## What changes

- **libneo:** `kernel_accepts!(SYS_X, Kind)` and `kernel_refuses!(SYS_X, Kind)` declare, beside the call, the kind
  of handle the code gives a syscall. They expand to a constant: no run-time cost. Typed wrappers
  `sys_close_net_dial` and `sys_close_process` carry the declaration; the fetch broker uses the first.
- **xtask:** `cargo xtask syscall-closure` reads the declarations a scenario's programs reach, under the same
  `#[cfg]`, and reads how the scenario's kernel sorts handles in that syscall (`match` and `matches!`). A declared
  acceptance the kernel refuses is a finding; a sort the check cannot read is a problem, never a pass.
- A handle of one type wrapped as another (`FileHandle(x.0)`) is a warning, not a failure, with the list to migrate
  in the note.

## What the check is, and is not

- **A check of the kind only.** It shows the scenario's kernel has a path in the syscall that takes a handle of that
  kind. It is not a proof for a particular call: the slot, the handle's rights or its state can still refuse it.
- **A kind accepted only inside an `if` is not "accepted".** It fails as "cannot tell" unless the declaration names
  something that condition names: `kernel_accepts!(SYS_CLOSE, NetDial, when = STDOUT_FD)`.
- **`when = NAME` is the author's attestation.** The check verifies the spelling (NAME is in the kernel's
  condition; absent or wrong fails). It does **not** verify that the condition constrains the handle passed. Each
  such pass is printed as "accepted under an attested condition ... NOT verified" and counted apart in the summary.
  There are none in the tree today.
- **A sort inside a `match` scrutinee never adds an acceptance.** It can refuse a kind or make the result
  conditional (which fails); the check does not follow its result into the arms.
- The remaining limits (a fall-through with its own logic, refusals outside `syscall.rs`, several handlers in one
  arm) are each pinned by a `limit_*` test, so changing one is deliberate.

## Evidence

- **Known answer on the real sources:** `NetDial` given to `SYS_CLOSE` is refused in both lineage kernels at
  `d5000293e` and accepted at `787b1d2d0`; the tests keep both versions of `sys_close_impl` as fixtures and run the
  T9 leg through the whole check (one finding before, none after).
- **The closure result is unchanged by this PR.** `main` has no `syscall-closure` command until the closure PR
  lands, so the comparison is between this branch's closure commits and its head, on the same base (main
  `9ec1a6f5a`):
  - closure commits only (`c309cd106`): `612 scenarios, 350 program builds; 0 finding(s), 0 trap(s), 0 problem(s),
    0 stale allow-list entr(ies); 1534 call(s) allowed`
  - this head (`44fb9fdce`): `612 scenarios, 350 program builds, 119 handle-kind declaration(s) checked (by kind
    only), 0 of them accepted under an attested condition (the condition's relation to the handle is not verified);
    0 finding(s), 0 trap(s), 0 problem(s), 0 stale allow-list entr(ies); 1534 call(s) allowed`
- **Reviews:** relay 996 (`Plans/RETURN-2026-12-13-syscall-kind-check-janus.md`) and relay 1013
  (`Plans/RETURN-2026-12-13-syscall-kind-check-r2-janus.md`); every point is closed or stated as a limit above. PM's
  read of the last commit: FILL IN.
- **Prior art:** none borrowed. The check reads this repository's own kernel source.
- **Weakened:** nothing. The scanner fix in `extent()` (a cfg'd-out arm with a struct pattern) makes the closure
  check read fewer arms as live; the closure result above is unchanged.
- Head, PR run and close-gate after the final rebase: FILL IN AT OPEN.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AF7X2ND4npNFRxA5WQ4hes
