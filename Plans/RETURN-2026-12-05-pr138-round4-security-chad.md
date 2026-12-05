This is the security read for #138.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #138 round-4 security re-check (Chad)

Reviewed `e0983e23` on `claude/ot125-a0a-actions-image-a`, including fix range `2cd2387a..e0983e23`, against my previous security RETURN.

## 1. The pre-ship lock blocker — FAIL: the permission delivery is bounded, but another Arthur reply still blocks forever

The five named permission-delivery stops are fixed in image A. The reply and picked path each have their own 5 s deadline, and each `EAGAIN` runs `between`, which serves the lock first (`userland/neo-init/src/desktop_session.rs:2525-2557, 5245-5271`). Thus a peer that ignores the reply is abandoned after 5 s; if it takes the reply at the last instant and ignores the path, the path has another 5 s (10 s cumulative). `O`, `R`, the decision byte, and `A` share one 5 s lend deadline (`desktop_session.rs:5310-5322, 5336-5363`; `userland/libneo/src/atrium_lend.rs:57-85`), so ignoring `O` or `G`/`N` ends that lend no later than 5 s after the lend begins (15 s cumulative after maximally late reply and path). Those retries also run `between`, so Super+L and the idle lock are serviced during, rather than after, the bound (`desktop_session.rs:2533-2539`). After `G`, `sys_try_grant` has a fresh 5 s bound and deliberately does not service the lock between tries (`desktop_session.rs:5295-5305`); therefore a peer that never takes the grant can delay lock processing by at most 5 s, and the maximally serial delivery bound is 20 s from its start.

The `stallreply` QEMU leg is a valid witness for the reply case: it requires the SAK lock, the drawn password prompt, and then the undelivered refusal while Arthur ignores the reply (`tools/xtask/src/login_scenarios.rs:1837-1845`), and requires `REFUSED_UNDELIVERED` in the persisted chain (`login_scenarios.rs:1855-1865`).

However, something else on image A's WM loop still blocks on Arthur. `OP_PERMISSION_DONE` answers through the ordinary `send_reply_status` (`desktop_session.rs:2566-2585`), and the non-`atrium-apps` `reply_send` is still blocking `sys_send` with no deadline or lock service (`desktop_session.rs:3219-3231`). Concrete input: complete a permission action, send a valid `OP_PERMISSION_DONE`, and never receive its reply. The WM parks indefinitely in that send, so Super+L's route can engage in the kernel but the WM cannot run `lock::service` to draw the lock, and the idle lock is likewise delayed without bound. The original pre-ship availability blocker therefore remains.

## 2. Closed or misbehaving peer during image-A permission delivery — PASS

For image A, a failed/closed try, a wrong control byte, or expiry becomes `Ok(false)` from the shared delivery implementation; the handler calls `permission::undelivered` and then continues the session loop (`userland/neo-init/src/desktop_session.rs:2541-2564, 5248-5271, 5313-5318, 5352-5363`). The old image-A `break 'serve Some(35)` permission path is gone. Therefore a peer failure at the reply, path, `O`, ready/decision, grant, or ack ends that request, not the WM session. The blocking `OP_PERMISSION_DONE` counterexample above is an availability failure, not a remaining fault-35 exit.

## 3. No authority leak from refused-as-undelivered — PASS

The session records the candidate cap before delivery so the lock and cleanup can reach it (`userland/neo-init/src/desktop_session/permission.rs:130-138`). On an undelivered result, `undelivered` snapshots the action metadata, calls `revoke_lent`, emits the undelivered line, and appends the refusal record (`permission.rs:812-825`). `revoke_lent` clears the globally published cap, takes the session's cap and revokes its derivation graph, and takes the associated action metadata (`permission.rs:153-163`). This covers failure before a grant (nothing reached Arthur), failure at the grant (the try did not transfer it), and failure after transfer while waiting for `A` (the transferred derivation is revoked). If the lock already revoked it, `settle` clears the same session fields and records `DONE_LOCKED` first (`permission.rs:140-150, 223-233`). `Refusal::Undelivered` maps to the dedicated `REFUSED_UNDELIVERED` record (`userland/picker-core/src/refusal.rs:56-58, 78-92`; `userland/action-log-core/src/lib.rs:93-96`). No refused-as-undelivered request leaves a usable or session-held cap behind.

## 4. Nothing weakened — PASS

I found no security weakening in `2cd2387a..e0983e23`. The range replaces image A's blocking permission reply/path/lend with try-based bounded delivery, reuses that implementation for the client-table lend, adds the undelivered refusal/record and revoke path, enables the required product-kernel syscall feature, and extends the QEMU witness. The remaining ordinary blocking reply path above predates this fix and means the stated blocker is incomplete; it is not a regression introduced by the range.

Focused verification at `e0983e23`: `cargo test -p atrium-logic-tests lend_kats::decided` passed 5/5; `cargo test -p picker-core every_refusal_leaves_a_record_and_a_line` passed 1/1; `cargo test -p xtask product_image_pairs_arthur_actions` passed 1/1; `git diff --check 2cd2387a..e0983e23` passed.
