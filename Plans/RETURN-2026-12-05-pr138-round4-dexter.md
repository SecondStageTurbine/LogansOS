<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 496, #138 OT-125 A0a code re-check, round 4 (Dexter)

Reviewed head: `claude/ot125-a0a-actions-image-a` at
`e0983e23b3d9725c89e976a8881d13d40f4d915d` (`e0983e23`).
Fix range: `2cd2387a..e0983e23` (one commit, 12 files, +369/−142). Base: `2cd2387a`, the previous
head after its rebase.
Dispatch: `Plans/DISPATCH-2026-12-05-relays-496-497-pr138-round4.md`, Section 496.
Reviewer: Dexter (DeepSeek). This is a review only: no file on the PR branch was changed.
Worktree: `/home/logans/workers/dexter` (this RETURN's branch). The PR head was read in a detached
review worktree, `/tmp/pr138-r4`, created from that tree; nothing from it was committed.

**Gate evidence checked.** CI run
[`47438551001`](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47438551001) is on exactly
`e0983e23b3d9725c89e976a8881d13d40f4d915d`, `conclusion: success`: all four QEMU shards (1/4–4/4),
`Host Tests, Format & Lint`, `Build Checks (product build, feature clippy, SPDX, identity)`, the
product kernel boot, the production RNG seed boot, and the decoder fuzz; `Batch report` is skipped on
this plain PR run. Locally at the head: `cargo test -p atrium-logic-tests` = 170 passed;
`cargo test -p picker-core` = 21 passed; `cargo test -p xtask product_image_pairs_arthur_actions` = 1
passed; `cargo test -p xtask every_permission_refusal_goes_through_the_recorder` = 1 passed;
`cargo fmt --all --check` and `git diff --check 2cd2387a..e0983e23` clean.

## Verdict

| Item | Status |
|---|---|
| D1 — the decision bytes are pinned as literals, not the constants | **PASS** |
| D2 — image A's grant after `G` is bounded; the shared `lend` is the host-tested one | **PASS** (one coverage note) |
| D3 — the `holdready` leg expects `N`, no cap, the chain's `DONE_LOCKED`, and can fail | **PASS** (two wording notes) |
| `ipc-try-send` in the product kernel — surface and necessity | **PASS** |
| Nothing weakened in the fix range | **PASS** (the ordinary `reply_send` blocker is pre-existing) |

The round-4 fix does what D2/D3 ask: image A no longer has a blocking permission reply, picked-path
send or grant; it uses the same `atrium_lend::lend` state machine the host tests exercise, with a
recorded `REFUSED_UNDELIVERED` when delivery fails, and the `holdready` leg reaches the `N` path in
QEMU. Two things in the dispatch wording need correcting: `N` is status **31**, not 33, and the
`holdready` leg cannot assert a read through a cap because `N` delivers none. The remaining blocking
ordinary reply (`reply_send`) is Chad's 497 finding and predates this range.

## Checklist

### D1 — PASS: the decision bytes are pinned as literals, not as the constants the code sends.

- The encoding is one byte after the client's `R`: `LEND_GRANT = b'G'`, `LEND_NONE = b'N'`
  (`userland/libneo/src/atrium_lend.rs:91-92`), sent by `Decision::try_grant`
  (`atrium_lend.rs:120-142`): `N` and `refused = true` when `may()` is false, `G` then the grant
  otherwise.
- The new host test pins the constants to the ADR-060 literals, not to themselves:
  `the_decision_bytes_are_g_and_n`, `tools/atrium-logic-tests/src/lend_kats.rs:242-248`:
  `assert_eq!(LEND_GRANT, 0x47); assert_eq!(LEND_NONE, 0x4e);`.
- The mock channel now asserts the raw bytes, not the constants: `io.sent == [0x4e]` for `N`
  (`lend_kats.rs:274`, `:295`) and `[0x47]` for `G` (`:315`), with `io.granted == 0` after each `N`
  (`:275`, `:296`).
- **I made the pin fail:** I changed `LEND_GRANT` to `b'X'` in the review worktree and ran
  `cargo test -p atrium-logic-tests the_decision_bytes_are_g_and_n`; it failed with
  `left: 88, right: 71`, i.e. the test notices the constant moving. I restored the file; the review
  worktree is clean (`git status --porcelain` empty).
- **Concrete input:** change `LEND_GRANT` to any byte other than `0x47` (or `LEND_NONE` other than
  `0x4e`); the test fails and the mock's raw-byte assertions fail with it.

### D2 — PASS: image A's grant after `G` is bounded, and the lend is the host-tested state machine.

- Image A's `Request::Permission` arm now builds the reply with `encode_reply` and delivers it, the
  picked path, and the lend through `permission_lend` (`userland/neo-init/src/desktop_session.rs:2519-2564`,
  the image-A block at `:2525-2564`). The reply and picked path use `permission_lend::send`
  (`:2543`, `:2547`), each bounded by `STEP_NS` = 5 s (`desktop_session.rs:5245-5271`), and each
  retry runs `between` first (`:2533-2539`), which serves the lock, the pointer's SAK chords and a
  yield. The old blocking `send_reply_status` call is now `atrium-apps`-only (`:2455-2464`).
- The lend goes through `permission_lend::lend` (`desktop_session.rs:2549-2555`), which calls
  `libneo::atrium_lend::lend` (`desktop_session.rs:5338-5365`, the call at `:5353`). That is the same
  state machine the host tests drive: `lend_kats::decided` covers a lock before `R`
  (`tools/atrium-logic-tests/src/lend_kats.rs:251-269`), a lock while the decision byte waits
  (`:271-290`), `G` then exactly one grant with no retry between (`:292-315`), and a grant that
  breaks the contract after `G` being a failure rather than a retry (`:317-334`).
- The grant after `G` is explicitly bounded: `Io::grant` loops `sys_try_grant` with its own
  `STEP_NS` deadline and returns `Try::Failed` on `EAGAIN` past it (`desktop_session.rs:5295-5306`);
  the old image-A permission's blocking `sys_grant` (inside `lend_decided`) and the whole
  `lend_decided` function are gone (`grep` finds no code call site).
- A peer that reads `G` and never calls `sys_recv_grant` therefore gets `Lent::Failed(Step::Grant)`
  from `atrium_lend::lend`, `deliver()` returns `Ok(false)` (`desktop_session.rs:2551-2557`), and
  `permission::undelivered` runs (`:2559-2563`): it snapshots the action metadata, calls
  `session.revoke_lent()` (revokes the cap and notes `Done`), logs
  `refused reason=undelivered`, and appends `REFUSED_UNDELIVERED`
  (`userland/neo-init/src/desktop_session/permission.rs:815-825`; the constant is 11 at
  `userland/action-log-core/src/lib.rs:93-96`, the record/line mapping at
  `userland/picker-core/src/refusal.rs:91,109`). The WM then continues its session loop; no
  `break 'serve Some(35)` remains on this path.
- **Concrete input for the claimed behaviour:** a peer that sends `R`, reads `G`, and yields without
  `sys_recv_grant`. `Io::grant` returns `Failed` at the 5 s deadline and the action log carries the
  Done plus `Refused UNDELIVERED`. **Coverage note:** that exact G-then-no-grant case has no
  dedicated QEMU leg; the `holdready` leg below covers `N`, and `stallreply` covers the reply step.
  The host test `a_grant_that_isnt_ready_after_g_is_a_failure_not_a_retry` (`lend_kats.rs:317-334`)
  covers the `Decision` contract, not the concrete `sys_try_grant` loop. I read the concrete loop as
  the evidence; if the PM wants a gate witness, a probe that reads `G` and skips `sys_recv_grant`
  would be the input.
- **Scope note (not this range's regression):** image A's ordinary replies still use
  `reply_send`'s blocking `sys_send` (`desktop_session.rs:3225-3231`), so `OP_PERMISSION_DONE` and
  other non-permission replies can still hold the WM. That is pre-existing, is exactly Chad's 497
  finding, and is outside `2cd2387a..e0983e23`; it does not change this item's pass for the
  permission-delivery steps.

### D3 — PASS: the `holdready` leg asserts the `N` path, the no-cap denial and `DONE_LOCKED`, and it can fail.

- The probe: `holdready` sets `HOLD_LEND_NS` to 3.5 s, asks for a read of `/neofs/escape.txt`, and
  `respond()` enters the normal permission path (`userland/neo-arthur/src/desktop_actions.rs:281-295`).
  The hold is read after the picked path and before Arthur takes `O`
  (`userland/neo-arthur/src/showcase_surface.rs:1268-1282`), and it logs
  `DESKTOP arthur lend delay armed` before holding (`:1275-1276`).
- The script: after the picker (`PICK_ONCE`), it waits for `DESKTOP arthur lend delay armed`, then
  sends `PAUSE, HMP_SUPER_L`, and waits for
  `DESKTOP arthur permission action=read path=/neofs/escape.txt status=31`
  (`tools/xtask/src/login_scenarios.rs:321-332`). The expected serial sequence is the picker, the
  once answer, `lent revoked reason=lock`, `LOCK locked reason=sak`,
  `PERMISSION lend refused reason=locked`, and the unlock (`login_scenarios.rs:1547-1553`). The
  recomputed action-log chain is `Asked`, `AllowedOnce`, `Done` with `DONE_LOCKED`
  (`login_scenarios.rs:1721-1723`); `UNLOCKS` is 5 → 6 (`userland/neo-init/src/desktop_session/lock.rs:693`).
- Why this is the `N` path, and why it can fail: `showcase_surface.rs:1291-1303` reads exactly one
  decision byte; `LEND_NONE` returns `STATUS_PERMISSION_DENIED` with `None` and never reads a grant
  (`:1297-1301`), while `LEND_GRANT` would enter `sys_recv_grant` (`:1304`). `STATUS_PERMISSION_DENIED`
  is 31 (`userland/libneo/src/atrium_protocol.rs:90`). `permission_lend::lend` emits
  `PERMISSION lend refused reason=locked` only when `io.decision.refused()` is true
  (`desktop_session.rs:5356-5360`), i.e. only after `Decision` sent `N` (`atrium_lend.rs:120-128`).
  If the WM sent `G` instead, Arthur would block in `sys_recv_grant` and never print `status=31`; the
  step waits for that exact line, so the scenario times out/fails. The `holdready` step is therefore
  a falsifiable test of the `N` path, not a code-read only.
- **Wording note 1 — status:** the dispatch says "status 33"; the correct `N` answer is **31**
  (`STATUS_PERMISSION_DENIED`), and the leg asserts 31. 33 is `STATUS_PERMISSION_PATH`, the path
  refusal used by the `lockqueue`/`stall` legs, not the `N`/no-cap answer. The code and test are
  consistent with the ADR-060 amendment; the dispatch's 33 is a typo.
- **Wording note 2 — the kept cap's read:** this leg does not assert a read through a kept cap,
  because `N` delivers no cap to Arthur at all. The kept-cap read failure is covered by the adjacent
  legs: `lockhold` (`DESKTOP arthur lock hold read=-`, `login_scenarios.rs:1531`, `:1813`) and
  `lockqueue` (`DESKTOP arthur lock queue status=33 read=-`, `:1541`, `:1835`). In `holdready`, the
  cap's revocation is asserted by `PERMISSION lent revoked reason=lock` and by the chain's
  `Done DONE_LOCKED`; a read through the cap cannot occur on the `N` path. The dispatch's wording
  should name those adjacent assertions, not a `holdready` read.

### `ipc-try-send` in the product kernel — PASS: it adds the three non-parking IPC syscalls, and the new delivery needs two of them.

- The feature already existed as OT-88 A0k: `kernel/Cargo.toml:605` (`ipc-try-send = []`). It gates
  `SYS_TRY_SEND` 0x1B7, `SYS_TRY_GRANT` 0x1B8 and `SYS_TRY_RECV_GRANT` 0x1B9
  (`kernel/src/arch/x86_64/syscall.rs:393-403`), their dispatch arms (`:1448-1453`), and the
  non-parking IPC bodies `try_send`, `try_grant`, `try_recv_grant`
  (`kernel/src/ipc/mod.rs:337-...`, `:383-...`, `:438-...`). This range enables the feature in the
  product kernel (`tools/xtask/src/main.rs:8591-8595`) and in the boot-test kernel
  (`kernel/Cargo.toml:1192`, `neo-test-arthur-permission`); `product_image_pairs_arthur_actions`
  asserts the product list (`tools/xtask/src/main.rs:31216-31217`).
- It is needed: the new image-A `permission_lend` calls `libneo::sys_try_send` for the reply, the
  picked path and `O`/the decision byte (`desktop_session.rs:5266`, `:5293`, `:5311`) and
  `libneo::sys_try_grant` for the grant (`:5300`). Without the feature those syscalls are ENOSYS, so
  every reply/path try and the grant would be `Try::Failed` and every permission would be refused
  as undelivered. `SYS_TRY_RECV` (the ready/ack reads) is already in the product kernel through
  `atrium-pointer-forward` (`tools/xtask/src/main.rs:8523`), so only the send/grant half is new.
- Surface/authority: these are non-parking variants of existing `SEND`/`GRANT`/`RECV_GRANT`; they
  check the same channel rights and grantor rights (`syscall.rs:6906-6990`) and add no new
  capability. The feature also exposes `SYS_TRY_RECV_GRANT`, which image A does not call; that is
  existing A0k surface, not a new authority.

### Nothing weakened — PASS.

- The fix range is one commit over 12 files, and no test was deleted: `lend_kats` replaces three
  constant assertions with raw-byte assertions plus the new pin (stricter); `picker-core`'s refusal
  table grows 11 → 12 with the new slot and the existing exhaustiveness test updated
  (`userland/picker-core/src/tests.rs:482`); `UNLOCKS` 5 → 6 (`lock.rs:693`); boot 1's picker count
  13 → 14 (`login_scenarios.rs:1783`); the new serial and chain assertions are additions
  (`login_scenarios.rs:1547-1553`, `:1721-1723`, `:1840-1845`, `:1857-1865`).
- The image-A permission path is strictly stronger: the old unbounded `sys_send` for the reply/path
  and blocking `sys_grant` are gone; a failed or stalled delivery now revokes and records instead of
  `break 'serve Some(35)`. The host tests' `lend` state machine is unchanged and still exercised
  (`atrium_lend.rs:57-85`; `lend_kats.rs:251-334`).
- The feature changes are additive only: `neo-test-arthur-permission` gains `ipc-try-send`
  (`kernel/Cargo.toml:1192`), and `PRODUCT_IMAGE_KERNEL_FEATURES` gains it
  (`tools/xtask/src/main.rs:8595`); no feature is removed.
- The ordinary blocking `reply_send` (`desktop_session.rs:3225-3231`) is **not** introduced by this
  range; it is the pre-existing path Chad 497 names. The range neither weakens nor fixes it.
- `git diff --check 2cd2387a..e0983e23` and `cargo fmt --all --check` are clean.

## What I ran

- Read the full range `2cd2387a..e0983e23` (12 files) and the PR's re-check notes; read the new
  `permission_lend`, the image-A delivery, `permission::undelivered`, `Refusal::Undelivered`, the
  kernel `ipc-try-send` gates, and the `holdready`/`stallreply` scenario and chain code.
- `cargo test -p atrium-logic-tests` at the head: 170 passed, 0 failed.
- `cargo test -p picker-core`: 21 passed, 0 failed.
- `cargo test -p xtask product_image_pairs_arthur_actions`: 1 passed.
- `cargo test -p xtask every_permission_refusal_goes_through_the_recorder`: 1 passed.
- Mutation for D1: changed `LEND_GRANT` to `b'X'`; `the_decision_bytes_are_g_and_n` failed
  (`left: 88, right: 71`); restored the file; `git status --porcelain` empty.
- Verified CI run `47438551001` through the GitHub API: head
  `e0983e23b3d9725c89e976a8881d13d40f4d915d`, `conclusion: success`, all four QEMU shards plus host,
  build, product kernel boot, RNG seed boot and decoder fuzz. I did not run QEMU locally; the CI run
  is the gate.

**Bottom line:** D1, D2, D3 and `ipc-try-send` pass, and the range does not weaken a test or guard.
The permission delivery is bounded and lock-serving, the `N` path is now a real QEMU leg, and the
grant after `G` is bounded through the same `Decision`/`lend` code the host tests cover. Two
corrections for the dispatch: the `N` status is 31 (not 33), and the `holdready` leg has no cap to
read; the kept-cap read is the adjacent `lockhold`/`lockqueue` assertion. The one remaining
availability blocker is the ordinary `reply_send` path, which is pre-existing and is Chad's 497
finding, not a regression in this range.
