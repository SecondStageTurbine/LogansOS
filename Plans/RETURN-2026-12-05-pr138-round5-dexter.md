<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 515, #138 OT-125 A0a diff re-check, round 5 (Dexter)

Reviewed head: `claude/ot125-a0a-actions-image-a` at
`6c22bdcdbfe317aec61ad14332a4f212f487b491` (`6c22bdcd`).
Fix range: `e0983e23..6c22bdcd` (two commits, 5 files, +229/−88). Base: `e0983e23`, the
round-4 head.
Dispatch: `Plans/DISPATCH-2026-12-05-relays-514-515-pr138-round5.md`, Section 515.
Reviewer: Dexter (DeepSeek). Review only: no file on the PR branch was changed.
Worktree: `/home/logans/workers/dexter` (this RETURN's branch). The head was read in a
detached review worktree, `/tmp/pr138-r5` (`6c22bdcd`); nothing from it was committed.

**Gate evidence checked.** CI run
[`47463798194`](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47463798194) is
on exactly `6c22bdcdbfe317aec61ad14332a4f212f487b491`, `conclusion: success`,
`event: workflow_dispatch`, attempt 1: all four QEMU shards (1/4–4/4),
`Host Tests, Format & Lint`, `Build Checks (product build, feature clippy, SPDX,
identity)`, the product kernel boot, the production RNG seed boot, and the decoder fuzz.
`Batch report` is skipped on this plain PR run. Locally at the head:
`git diff --check e0983e23..6c22bdcd` clean; `cargo fmt --all --check` clean. I did not run
QEMU locally; the CI run is the gate.

## Verdict

| Item | Status |
|---|---|
| 1. The owed-reply path: a reply is sent exactly once, in order, never dropped silently; a reply undelivered within the bound is recorded; the client-table build keeps its old bound | **FAIL** — the single-pending/once/in-order mechanism is correct and the apps bound is unchanged, but in **image A** the owed reply is retried only at the top of the session poll loop. Two arms send a reply and then leave that loop for a blocking step, so the reply is stranded and the WM parks: `OP_YIELD_FOCUS` → `home::resume`'s blocking `send_intent`, and `OP_DESTROY_SURFACE` → `sys_wait(process, 0)`. The new `donestall` leg covers neither. |
| 2. The compile fix in `6c22bdcd` changes nothing else | **PASS** — one file, one line: the `EDITOR_LAUNCHES` type is named in full at its only use; the commit's `--numstat` is `1 1`. |
| 3. Round-4 notes folded in. Nothing weakened | **PASS** — the three notes are recorded in the PR body, the status-31/no-cap assertions still stand, and this round adds assertions and a test-only probe; no test, guard or budget is loosened. |

## 1 — FAIL: the owed reply is once and in order, but image A can leave it owed across a blocking step

### What passes in the mechanism

- **Exactly once.** There is one `Pending` (`userland/neo-init/src/desktop_session.rs:1570-1573`);
  `defer` refuses to queue a second reply while one is owed (`:1646-1648`); `flush` clears
  the slot only on a successful `REPLY_LEN` try-send (`:1681-1685`). A reply is never
  retried after it has been delivered.
- **In order.** The session loop takes no request of Arthur's while a reply is owed:
  `let arthur_turn = match arthur_reply::flush(None) { Ok(()) => !arthur_reply::owed(), ... }`
  then `if arthur_turn { try_recv_request(...) }` (`:2319-2330`). The client table has the
  same gate (`apps::flush_arthur` before `apps::turns`, and `!apps::arthur_owed()` before
  his request, `:2281-2285`, `:2315`).
- **The client-table build keeps its old bound.** `apps::flush_arthur` is
  `arthur_reply::flush(Some(REPLY_NS))` (`:3503-3505`) with `REPLY_NS = 5_000_000_000`
  (`:3464`), the same 5 s as before the move out of `mod apps`; past it the reply is
  `Err(hung)` (`:1691`) and the apps build logs it and contains Arthur
  (`apps::log_arthur`, `:3802`; `break 'serve Some(24)` at `:2281-2284`). The client-table
  `apps::Pending.generation` stale-reply guard is untouched (`:3475-3483`; the guard
  itself at `:4346-4349`; it is still the `apps` slot's type, not the root `Pending`).
- **The permission path's undelivered record is unchanged.** The round-4
  `permission_lend` still bounds each step at `STEP_NS = 5 s` (`:5323`); a failed or
  stalled reply/path/lend ends the request at `Ok(false)` and calls
  `permission::undelivered` (`:2713`), which revokes and appends
  `REFUSED_UNDELIVERED`/`refused reason=undelivered`
  (`userland/neo-init/src/desktop_session/permission.rs:815-825`;
  `userland/picker-core/src/refusal.rs:91,109`). That is the bound-and-record path in
  image A; the general owed reply deliberately has `bound = None` (`:1672-1674`).

### The fail: the retry is loop-local, and two image-A arms leave the loop

The retry lives at the top of the inner poll loop (`:2320`). In image A, the `Armed` guard
is installed for the session (`:2216`), so `reply_send` (`:3377-3382`) routes every reply
on Arthur's surface through `arthur_reply::defer`. Two request arms send a reply and then
enter a blocking step without returning to that loop:

1. **`OP_YIELD_FOCUS` → `home::resume`.** The arm sends the ack at `:2786`; the owed
   reply is settled before the resume **only for the client table**
   (`#[cfg(feature = "atrium-apps")] apps::settle_arthur`, `:2796-2810`). Image A
   (`not(atrium-apps)`) goes straight to `home::hold` (`:2811`) and
   `home::resume` (`:2831`). `home::resume`'s `send_intent` is a blocking `sys_send` on the
   session channel (`home::send_intent`, `:6899-6902`). Arthur is parked in
   `recv_reply` on the **surface** channel waiting for the owed ack (`yield_focus` is a
   send-then-receive: `userland/libneo/src/atrium_client.rs:42-54,72`); the WM parks in
   `send_intent`, and the ack is never flushed. The lock is not served while this happens.
2. **`OP_DESTROY_SURFACE` → `sys_wait`.** The arm sends the destroy ack at `:2565`, then
   `break 'serve None` at `:2584`. Image A then runs `sys_wait(process, 0)` (`:2921`), a
   blocking wait. Arthur's `destroy` waits for that ack in `recv_reply`
   (`userland/neo-arthur/src/showcase_surface.rs:339-353`), so an owed destroy ack is
   stranded and Arthur never exits for the wait to return.

**Concrete input (the primary one).** On the shipped image — image A (no `atrium-apps`)
with the product kernel, which has `ipc-try-send` (`tools/xtask/src/main.rs:8595`) and
`desktop-pointer`, so `Armed` is installed (`:2216`) — press **Esc** in Arthur's window.
Arthur sends `OP_YIELD_FOCUS` and only then enters `recv_reply` for the ack. The WM's
`sys_try_send` succeeds only if a receiver is already parked
(`kernel/src/ipc/mod.rs:337-376`); the receive handoff wakes Arthur and defers preemption
for the current thread (`continue_current_after_receive`, `kernel/src/ipc/mod.rs:312`;
`HANDOFF_PREEMPT_DEFER_TICKS = 32`, `kernel/src/sched/scheduler.rs:67,1894-1900`), so the
WM's try-send gets `EAGAIN` and stores the ack (`:1652-1659`). The arm then enters
`home::resume` and parks in `send_intent` while Arthur is parked on the surface: the ack
is owed forever and the WM is not serving the lock. The second input is the same race on
the destroy ack: the session then hangs in `sys_wait`.

**Why the existing gate does not see it.**
- The image-A QEMU legs that exercise Esc/Yield are `desktop_full_boot` and
  `desktop_lens_pointer_boot`, but their kernels are `neo-test-desktop-full-boot =
  ["neo-test-desktop-pointer"]` and `neo-test-desktop-lens-pointer-boot =
  ["neo-test-desktop-pointer"]` (`kernel/Cargo.toml:1296,1305`), which do **not** include
  `ipc-try-send`. On those kernels `defer` returns `None` on `ENOSYS` (`:1651`) and
  `reply_send` takes the old blocking `sys_send` (`:3381`) — the same behavior as before
  this range, so the seam cannot reproduce there.
- The kernel that **does** have `ipc-try-send` (`neo-test-arthur-permission`,
  `kernel/Cargo.toml:1192`) runs `login_arthur_permission`, whose script sends
  `OP_PERMISSION_DONE` (the new `donestall` leg) but no `OP_YIELD_FOCUS`/`OP_DESTROY_SURFACE`
  with the reply owed. The `donestall` probe (`userland/neo-arthur/src/desktop_actions.rs:312-320`,
  `userland/neo-arthur/src/showcase_surface.rs:1400-1420`) proves the in-loop done reply;
  it does not cover either arm above.
- The product kernel boot job does not drive the desktop, so it does not exercise the
  yield either.

**Fix direction.** Settle the owed reply immediately before the blocking step, as the
client-table build does at `:2796`: an image-A analogue of `apps::settle_arthur` that
retries `flush(None)` with the same bounded, lock-serving `between` closure the round-4
`permission_lend` uses (`:5336-5348`; the `between` closure itself at `:2685-2692`), before
`home::resume` and before the `sys_wait` at
`:2921` (or make `send_intent` itself flush the pending reply first). Until then the
"every reply is a try, never a wait" claim in the PR body holds for the loop but not for
these two control-flow exits.

**Note (not a fail by itself).** `defer`'s `ENOSYS => None` (`:1651`) is a new branch
relative to the old `apps::defer_arthur_reply`, which returned `Some(false)` on anything
other than `REPLY_LEN`/`EAGAIN`. On the product (try-send present) this is unreachable;
on a kernel without it, the reply now takes the pre-#15 blocking send rather than failing.
It is the only client-table behaviour delta in the move, and it is in the safe direction.

## 2 — PASS: the compile fix changes nothing else

- `git show 6c22bdcd --numstat` is exactly `1 1 userland/neo-init/src/desktop_session.rs`.
- The one line is `desktop_session.rs:3855`:
  `static EDITOR_LAUNCHES: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);`
  — the same type, named in full at its only use, replacing `AtomicU32`.
- The first commit (`731c8a92`) dropped `AtomicU32` from `mod apps`' imports (`:3449` now
  has only `AtomicBool, Ordering`). `EDITOR_LAUNCHES` (behind `atrium-editor`) is the only
  remaining `AtomicU32` in that module; the fix restores it without re-adding the import,
  so the non-editor sets keep the import set they were linted with. CI run `47463798194`
  is green on this exact head, including the editor-boot-test build that failed on
  `731c8a92`. No other file or line is touched.

## 3 — PASS: round-4 notes folded in, nothing weakened

- **Round-4 notes are recorded and hold.** The PR body's "Dexter's round-4 notes" states
  the three corrections: the `N` answer is status 31 (`STATUS_PERMISSION_DENIED`), not 33;
  `holdready` lends no cap so it asserts no read through one, with the kept-cap read left
  to `lockhold`/`lockqueue`; and the G-then-no-`sys_recv_grant` case still has no QEMU leg
  (evidence is the concrete bounded `sys_try_grant` loop and the `Decision` host test,
  `userland/libneo/src/atrium_lend.rs:120-142`,
  `tools/atrium-logic-tests/src/lend_kats.rs:317-334`). The script still asserts status 31
  for `holdready` (`tools/xtask/src/login_scenarios.rs:333`) and keeps the adjacent
  `lockhold`/`lockqueue` assertions (`:1531`, `:1541`); nothing in this range moves them.
- **Nothing weakened.**
  - No test is removed or loosened; the two new `donestall` scan blocks add five serial
    assertions each (`login_scenarios.rs:1566-1570`, `:1865-1869`), and `UNLOCKS` goes
    6 → 7 per boot (`userland/neo-init/src/desktop_session/lock.rs:694`), matching the one
    new unlock per boot.
  - The probe is test-only: `donestall` and `permission_done_late` are behind
    `desktop-actions-probe` (`userland/neo-arthur/Cargo.toml:97`,
    `desktop_actions.rs:312`, `showcase_surface.rs:1399-1400`), and the product's Arthur
    list still excludes it (`tools/xtask/src/main.rs:31209`).
  - The refactor into `arthur_reply` moves the `apps` owed-reply code rather than
    duplicating or deleting it; `apps::arm_arthur`/`disarm_arthur`/`arthur_owed`/
    `flush_arthur` all delegate to it (`:3486-3505`), and the client table's
    `apps::Pending.generation` path is untouched. The removed `generation: 0` was the
    Arthur owed `Pending`'s dead field (always 0 and never read); the client table's
    `Pending` still has its generation (`:3475-3483`).
  - `apps`' `AtomicU32` import removal is compensated at the one use (`:3855`).

## What I ran / read

- Read the full `e0983e23..6c22bdcd` diff (5 files, +229/−88) and the PR body's round-5
  "Re-check fixes" and audit table; read `arthur_reply` (`:1562-1696`), the image-A and
  client-table loop gates (`:2281-2330`), `reply_send` (`:3377`), the `OP_YIELD_FOCUS`
  (`:2771-2841`) and `OP_DESTROY_SURFACE` (`:2513-2585`) arms, `home::resume`/
  `home::send_intent` (`:6899-6990`), `apps::flush_arthur`/`settle_arthur`
  (`:3503-3540`), `permission_lend` (`:5323-5410`), the `donestall` probe/legs, the
  kernel `try_send`/`try_recv` handoff and `HANDOFF_PREEMPT_DEFER_TICKS`, and the
  `ipc-try-send` feature lists (`kernel/Cargo.toml:1192,1296,1305`).
- `git diff --check e0983e23..6c22bdcd` — clean.
- `cargo fmt --all --check` at `6c22bdcd` — clean.
- Verified CI run `47463798194` through the GitHub API: head
  `6c22bdcdbfe317aec61ad14332a4f212f487b491`, `conclusion: success`, all four QEMU shards
  plus host, build, product kernel boot, RNG seed boot and decoder fuzz. I did not run
  QEMU locally; the CI run is the gate.

**Bottom line:** the round-5 root fix is right in shape and the in-loop `donestall` path
does what it says — one pending reply, in order, never retried after delivery, and the
client-table 5 s bound is unchanged. It is not complete for image A: the reply is retried
only at the top of the poll loop, and the `OP_YIELD_FOCUS` → `home::resume` and
`OP_DESTROY_SURFACE` → `sys_wait` arms leave that loop with the reply still owed and then
block. On the shipped combination (image A + a kernel with `ipc-try-send`) that can
strand the ack and park the WM; the QEMU legs that could exercise it either run a kernel
without `ipc-try-send` or do not yield. Settle the owed reply before those two blocking
steps and the item passes.
