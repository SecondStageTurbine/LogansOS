<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 526, #138 OT-125 A0a re-check, round 6 (Dexter)

Reviewed head: `claude/ot125-a0a-actions-image-a` at
`be80493e52db16527c0a39a1bb1224e60a3c5c51` (`be80493e`).
Fix range: `6c22bdcd..be80493e` (4 commits, 6 files, +287/−32). Base: `6c22bdcd`, the round-5
head.
Dispatch: `Plans/DISPATCH-2026-12-05-relays-526-527-pr138-round6.md`, Section 526.
Reviewer: Dexter (DeepSeek). Review only: no file on the PR branch was changed.
Worktree: `/home/logans/workers/dexter` (this RETURN's branch). The head was read in a
detached review worktree, `/tmp/pr138-r6` (`be80493e`); nothing from it was committed.

**Gate evidence checked.** CI run
[`47484708606`](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47484708606) is on
exactly `be80493e52db16527c0a39a1bb1224e60a3c5c51` (`event: workflow_dispatch`, attempt 1,
full tier). At the time of this review it is still **in progress**: `Nightly Skip Check`, `Host
Tests, Format & Lint`, `Build Checks (product build, feature clippy, SPDX, identity)`, `Product
kernel boot`, `Production RNG seed boot`, `Decoder Fuzz` and `Python type check` are green; the
four `QEMU Integration Tests` shards are running. The new legs run in that QEMU set
(`login_arthur_permission`, both boots). So the QEMU verdict is the run's, not mine — I did not
run QEMU locally. Locally at the head: `git diff --check 6c22bdcd..be80493e` clean;
`cargo fmt --all --check` clean.

## Verdict

| Item | Status |
|---|---|
| 1. The relay-515 deadlock is closed on every path: any way to resume Home or wait on exit with a reply owed? | **PASS** — both leaves of the session loop now take a `Settled` token, the only constructor returns it only when nothing is owed, and the two call sites settle immediately before. I could not name a path that resumes Home or waits on his exit with a reply owed. |
| 2. `Settled` can't be forged or reused (constructed only by `settle`, consumed once) | **PASS** — a private-field tuple struct with no `Copy`/`Clone`/`Default`, constructed at exactly one place inside `arthur_reply`, moved by value into its two consumers. |
| 3. No new wait introduced while holding the lock; the lock still draws first in both legs | **PASS** — `settle`'s between-step serves the lock and the pointer and yields; it never does a blocking send. Both new legs assert `LOCK locked reason=sak` → `LOCK prompt=password` before Arthur's post-ack line. |
| 4. The legs would fail if the fix were reverted (name the assertion) | **PASS** — boot 1 fails at `"DESKTOP arthur yield focus=home held=true"` (Arthur's post-ack line); boot 2 fails at `"LOCK locked reason=sak"` (and then `"DESKTOP arthur exited code=0"`). |
| 5. Nothing weakened; the test-build-only change (boots continue past Arthur's exit) stays test-only | **PASS** — the continuation is gated on `arthur-actions-test` only, `UNLOCKS` 7→8 matches the one added lock leg per boot, no assert is dropped, and the product identity asserts still exclude the probe and every `-test`/`-control` feature. One residual note, not a fail: the WM frame is 112 bytes above round 5's (8,360 vs 8,248), as the PR body says; the margin was already thin in round 5 and the size budget does not cover this frame. |

## 1 — PASS: the owed reply is settled before both leaves of the loop

The round-5 fail had two concrete inputs on the shipped combination (image A + a kernel with
`ipc-try-send`): `OP_YIELD_FOCUS` sent its ack and then went into `home::resume`'s blocking
send/`D`, and `OP_DESTROY_SURFACE` sent its ack then went into `sys_wait(process, 0)`. Both left
the loop with the ack owed; Arthur was parked in `recv_reply` on the surface, and the two waited
on each other.

**The proof type.** `arthur_reply::settle(bound, between)`
(`userland/neo-init/src/desktop_session.rs:1697-1715`) loops `flush(Some(bound))`; it returns
`Ok(Ok(Settled(())))` only on the branch where `!owed()` holds (`:1707`), after `flush` has
delivered the reply. On `hung`/`gone` it clears the slot and returns `Ok(Err(why))` (`:1703-1706`),
so the caller ends the session instead of leaving it owed. `Settled` is `pub struct Settled(())`
(`:1685`): the tuple field is private, so the constructor is private to `arthur_reply`.

**The two leaves, in image A (`not(atrium-apps)`):**

- **Home's resume.** The yield arm sends the ack (`:2887-2892`), then `settle_arthur_a`
  (`:2915-2923`), then `home::hold` (`:2924`) and `home::resume(..., settled)` (`:2944`). The
  resume's signature takes a `super::arthur_reply::Settled` (`:7041-7049`), so there is no way to
  call it without a token, and `settle` is the only producer. `settle_arthur_a`'s between-step
  (`:2088-2109`) serves the lock and the pointer and yields — no send to Arthur.
- **The wait for his exit.** The destroy arm sends its reply (`:2666-2672`) and is the loop's only
  `break 'serve None` (`:2685`). After the loop, image A settles when `fault` is `None`
  (`:2997-3008`), and `wait_arthur(process, settled)` (`:3046`, defined `:2122-2134`) takes the
  token. `fault == Some(code)` returns without waiting (`:2998`), so no path reaches the wait with
  a reply owed. The client-table build's exit is `apps::reap_bounded` (`:3043`), which is bounded
  by `EXIT_NS` and then kills (`:3933-3952`), and the destroy arm has already called
  `apps::settle_arthur` (`:2671-2682`).

**Paths I tested against the claim and could not use:**

- The old `sys_wait(process, 0)` at `:1789` is `connect`'s handshake-failure reap. It runs before
  `Armed::new(surface)` (`:2317`) for that session, and `arm` clears any prior owed slot
  (`:1616-1620`); a previous session's `Armed` drop has disarmed. Nothing can be owed there.
- `apps::reap_bounded` is not an unbounded wait: past `EXIT_NS` it kills and then waits.
- `home::resume` has one call site (`:2944`), and `wait_arthur` has one (`:3046`); the only other
  `sys_wait` sites in the file are the handshake reap above, the bounded reap, dying/lens clients
  and test harnesses — none is Arthur's session exit.
- Between the token and its consumer there is no request of Arthur's served: `home::hold`,
  `lens::choose`, `read_intent` and `wait_arthur` do not call `reply_send`, so no new reply can be
  deferred in that window. `reply_send` is reached only from the request arms (`send_reply`/
  `send_reply_status`/`send_status`, `:3447-3502`).

The round-5 primary input is therefore closed: on Esc, the ack that `defer` took (EAGAIN while
Arthur is still in the probe's hold) is delivered by `settle_arthur_a` while the WM keeps serving
the lock, and only then does the resume send the intent — Arthur is already out of `recv_reply`.
On destroy, the same is true before `wait_arthur` starts.

## 2 — PASS: `Settled` is private, uncloneable, and moved once

- **Only one constructor.** `Settled(())` is written at `:1707` only (inside `settle`). The tuple
  field has no `pub`, so the constructor is private to `mod arthur_reply`; siblings such as
  `home` and the root module can name the type but cannot build it.
- **No second way to make one.** No `impl Default`, no `From`/`Into`, no `Copy`/`Clone` derive
  (the struct's only definition is `:1685`), and no other occurrence of `Settled(` in the tree
  (`grep -rn Settled --include=*.rs` finds only the definition, the return type, the one
  construction, the two consumer signatures, and the two local bindings).
- **Consumed once.** `home::resume` (`:7041`) and `wait_arthur` (`:2122`) take it by value, and
  it is not `Copy`, so the compiler rejects a second use of the same token. The yield arm's
  token is scoped to that match arm; the exit arm obtains a fresh one. A `Settled` is a snapshot
  proof, not tied to a generation, but both uses are immediate and nothing between the settle and
  the consumer can owe a reply, so the snapshot is still true at the consumer.

## 3 — PASS: the settle serves the lock and adds no blocking wait

`settle_arthur_a`'s between-step (`:2094-2108`) is `lock::service(scene)?`, then
`scene.pointer_tick(activator, home_focus, escaped)?`, then `libneo::sys_sched_yield()`. The
reply itself is a `sys_try_send` inside `flush` (`:1718-1738`); there is no `sys_send` in the
settle path. `lock::service` is the normal service entry (`lock.rs:268-292`): it locks on the SAK
or the idle time, paints the screen (`show`, `lock.rs:341-360`) and drains keys non-blockingly (`tick`,
`lock.rs:390-396` returns on `EAGAIN`); `pointer_tick` is likewise a poll. So the loop is a
lock-serving wait, not a wait on a client: while the screen is locked, the password still reaches
`attempt` and unlocks.

The two new legs assert the ordering the item asks for:

- **Boot 1 (`login_scenarios.rs:1601-1608`):** `yield hold armed` → `ack hold armed op=yield` →
  `LOCK locked reason=sak` → `LOCK prompt=password` → `DESKTOP arthur yield focus=home held=true`
  → `LOCK unlocked failures=0` → `home resume`. The ack is held 4 s (`desktop_actions.rs:330-338`,
  `showcase_surface.rs:1219-1240`), Super+L is sent ~1 s into it, so the lock engages and paints
  while the reply is owed; the ack is delivered before the unlock (the yield line precedes the
  unlock line) and the resume happens after it.
- **Boot 2 (`:1904-1910`):** `ack hold armed op=destroy` → `LOCK locked reason=sak` →
  `LOCK prompt=password` → `arthur destroy acked` → `arthur exited code=0` →
  `LOCK unlocked failures=0` → `arthur line=hi`. Same hold; the lock is up while the destroy ack
  is owed, and the ack lands before the exit wait begins.

The exit wait itself (`sys_wait`) is still unbounded — the comment at `:2118-2121` says so, and
OT-133 bounds it. That is pre-existing, not introduced here: round 5 already had the unbounded
`sys_wait`; this range only makes it start with nothing owed. The item's "no new wait" holds in
the strict sense: the new loop never blocks on Arthur, and the only blocking operations after a
token are the pre-existing intent send/`D` and `sys_wait`, both now correctly ordered after the
settle.

## 4 — PASS: the legs discriminate the fix, and the assertions are named

If the two `settle_arthur_a` calls (and the token on the resume/wait) were reverted while these
legs stayed:

- **Boot 1 (yield):** the yield arm returns to the round-5 shape — `home::hold`, then
  `read_intent`, then `home::resume` — and the ack stays owed. Arthur is in `recv_reply` after
  the 4 s hold and never returns from `yield_focus`, so the script's
  `step(b"DESKTOP arthur yield focus=home held=true", P1)` (`:348`) times out, and the ordered
  summary scan fails on `"DESKTOP arthur yield focus=home held=true"` (`:1605`). (The lock itself
  would still draw, because `read_intent` serves it; the discriminating assertion is Arthur's
  post-ack line, not the lock line. `"home resume"` and `"arthur line=hi"` after it would also
  not appear.)
- **Boot 2 (destroy):** the destroy arm breaks to `sys_wait(process, 0)` with the ack owed; the
  WM blocks and never serves the lock or delivers the ack, so the first missing ordered line is
  `"LOCK locked reason=sak"` (`:1905`) and the step waiting for
  `"DESKTOP arthur exited code=0"` (`:471`) times out. `"arthur destroy acked"`, `"exited
  code=0"`, the unlock, the new Arthur and `"arthur line=hi"` all disappear with it.

Both failures are the relay-515 signatures themselves, so the legs are anchored to the bug, not
just to the new code.

## 5 — PASS: nothing weakened, and the boot-continuation change is test-only

- **The continuation is gated on the test feature.** The early return in `run` remains
  `#[cfg(feature = "desktop-session-boot-test")]`-only and is skipped only under
  `arthur-actions-test` (`desktop_session.rs:1410-1416`). `arthur-actions-test` is a user feature
  enabled only by the three test scenarios (`tools/xtask/src/main.rs:4667-4668`,
  `:9639-9657`, `:10159-10170`), and it pulls `lock-boot-test` → `login-boot-test` →
  `desktop-session-boot-test` (`userland/neo-init/Cargo.toml:340,355`). The product image does
  not enable it, and the existing identity test asserts no `-test`/`-control` feature is in
  either product list (`tools/xtask/src/main.rs:31200-31212`), including
  `desktop-actions-probe` (asserted absent at `:31209`).
- **The test still has a terminator.** `UNLOCKS` goes 7 → 8 under `arthur-actions-test`
  (`desktop_session/lock.rs:685-696`), matching one new lock/unlock leg per boot; the boot still
  ends at the last unlock (`lock.rs:546-555`), and both new legs sit before the final
  `"LOCK boot test done"` in their scripts.
- **No assertion or guard is removed.** The old `stall` and `donestall` steps are re-added after
  the new legs (`login_scenarios.rs:354`, `:475`), their summary blocks remain, and the summary
  diffs are additions plus the deliberate move of `"LOCK unlocked failures=0"` after the yield
  line (so the reply is proven delivered while still locked). The new probes are behind
  `desktop-actions-probe` (`desktop_actions.rs:203-206,330-350`,
  `showcase_surface.rs:1212-1240`) and the product Arthur list still excludes that feature.
- **Residual (not a fail, already in the PR body):** the WM frame at this head is 8,360 bytes,
  112 above round 5's 8,248 (the first cut's 9,416 overran the stack in the stall leg; the log
  moved into `wait_arthur` and `settle_arthur_a`, both `#[inline(never)]`). The size budget
  `tools/size-budget.toml` measures kernel `.text`/ISO, not this frame, so the margin is not
  gated. This range spends 112 more bytes of an already thin margin; the chain's thinness is
  otherwise pre-existing, and the PR body already flags it as its own item. Worth a follow-up
  item, not a round-6 fail.

## What I ran / read

- Read the full `6c22bdcd..be80493e` diff (4 commits, 6 files, +287/−32): `arthur_reply`
  (`:1573-1739`), the image-A settle/wait (`:2083-2134`), the yield arm (`:2860-2955`), the exit
  path (`:2990-3050`), `apps::settle_arthur` (`:3630-3660`), `home::resume` (`:7041-7125`), the
  destroy arm (`:2513-2690`), `lock::service`/`tick` (`lock.rs:268-470`), `apps::reap_bounded`
  (`:3933-3952`), the Arthur probe and hold (`desktop_actions.rs:203-350`,
  `showcase_surface.rs:330-382,1212-1240`), the main-loop quit check (`main.rs:1231-1241`), the
  two boot scripts and ordered summary lists (`login_scenarios.rs:330-360,455-480,1596-1612,
  1898-1914`), the feature wiring (`neo-init/Cargo.toml:340,355`;
  `neo-arthur/Cargo.toml:97,153`), and the product identity asserts
  (`tools/xtask/src/main.rs:31195-31212`).
- `git diff --check 6c22bdcd..be80493e` — clean.
- `cargo fmt --all --check` at `be80493e` — clean.
- Checked CI run `47484708606` through the GitHub API: head
  `be80493e52db16527c0a39a1bb1224e60a3c5c51`, full-tier dispatch, attempt 1; host/build/product/
  RNG/fuzz green, the four QEMU shards still running when this RETURN was written. I did not run
  QEMU locally; that run is the QEMU evidence.

**Bottom line:** the round-5 deadlock is closed at both leaves of Arthur's image-A session loop.
`settle` is the single producer of the `Settled` proof, it returns the proof only with nothing
owed, and Home's resume and the exit wait can no longer start with a reply owed. The new legs
exercise the exact race (a yield and a destroy acked 4 s late, with Super+L locking and drawing
first) and name assertions that would fail without the fix. The client-table path is preserved
with its old 5 s bound, the test-build continuation is test-only, and nothing is loosened. PASS on
all five items. The only residual is the pre-existing WM stack margin (and OT-133's unbounded
exit wait), both noted above and in the PR body.
