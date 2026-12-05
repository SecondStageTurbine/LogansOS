This is the security read for #138.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #138 round-5 security re-check (Chad)

Reviewed `6c22bdcd` on `claude/ot125-a0a-actions-image-a`, including fix range `e0983e23..6c22bdcd`, against my round-4 security RETURN.

## 1. The remaining reply blocker — PASS

No reply send to Arthur can still block the WM once image A's Arthur session is armed. `reply_send` now sends every encoded reply through `arthur_reply::defer`; on Arthur's surface that is `sys_try_send`, and `EAGAIN` records the exact reply as owed rather than entering a blocking send (`userland/neo-init/src/desktop_session.rs:1635-1663, 3322-3382`). The session loop serves the lock first on every pass, retries the one owed reply, and takes no next Arthur request until that reply is delivered (`desktop_session.rs:2232-2249, 2314-2333`). This covers every opcode using `send_reply`, `send_reply_status`, `send_status`, or `refuse`, including the former counterexample: `OP_PERMISSION_DONE` still calls `send_reply_status`, which now reaches that common path (`desktop_session.rs:2718-2737`).

The `donestall` leg is the direct witness: Arthur sends `OP_PERMISSION_DONE`, delays taking its reply for 10 s, and both boot scripts require the SAK lock and drawn password prompt before Arthur receives status 0 (`userland/neo-arthur/src/desktop_actions.rs:310-320`; `tools/xtask/src/login_scenarios.rs:333-337, 446-450, 1564-1570, 1863-1869`). Thus an ignored reply can stall Arthur's subsequent requests, but cannot park the WM or hold off Super+L/idle-lock service.

The lifecycle boundary is unchanged: after `OP_DESTROY_SURFACE`, image A leaves the serve loop and performs its blocking process wait (`desktop_session.rs:2564-2584, 2912-2921`). That is the pre-existing exit-wait blocking point audited below, not a blocking reply send.

## 2. The audit's remaining blocking points — unchanged, and still a separate pre-ship blocker

All five points are already on `main`: `git diff origin/main..6c22bdcd` has no hunk changing any of the spans cited below. All can be reached after the login session is already running: Home is shown and `LOGIN session started view=home` is logged before Home reads an intent and calls `arthur_session` (`desktop_session.rs:1293-1300, 1343-1360, 1373-1396`). Therefore an Arthur that stops answering at any one can still hold off the lock:

1. **Session-start handshake — already on `main`; yes.** Arthur uses `Link::Blocking` for the surface/buffer/focus handshake (`desktop_session.rs:1421-1453, 1704-1967, 2063-2075`). Those blocking sends, receives, and grants do not run `lock::service`, so a newly launched Arthur can stop at a handshake step after login has started and park the WM.
2. **G/K/D handoff — already on `main`; yes.** The WM blocks for Arthur's `G`/`M`, then sends `K` and the initial intent and blocks for `D` before entering the serve loop (`desktop_session.rs:2112-2121, 2131-2177`). No lock service occurs in those waits, so Arthur can hold off the lock there.
3. **Mailbox grant — already on `main`; yes.** Before the serve loop is armed, `resize::mint` calls blocking `grant_over` for the offer/ready/grant/ack exchange (`desktop_session.rs:2203-2217, 5297-5308, 5782-5791`). Arthur can stop at any peer-dependent step and hold off the lock.
4. **Home `send_intent`/resume — already on `main`; yes.** Image A's `send_intent` is a blocking `sys_send`, and resume then performs a blocking receive of `D` (`desktop_session.rs:6897-6902, 6913-6955`). A held Arthur that stops taking the intent or sending `D` parks the WM after the session has started.
5. **`sys_wait` on Arthur's exit — already on `main`; yes.** Once image A leaves the serve loop it calls `sys_wait(process, 0)` with no bound or lock service (`desktop_session.rs:2880-2885, 2912-2921`). Arthur can request destruction but remain alive, holding off the lock indefinitely.

None of these points is introduced by #138. They remain a real pre-ship availability blocker and should be tracked separately as the dispatch specifies; they do not block landing this PR under the stated rule.

## 3. Nothing weakened — PASS

I found no security weakening in `e0983e23..6c22bdcd`. The range moves image A's post-start Arthur replies onto the existing one-in-flight owed-reply discipline, preserves ordering by refusing to receive another Arthur request while one reply is owed, keeps the client-table build's 5 s failure bound, and adds the two-boot delayed-DONE witness. The unchanged blocking points above retain their prior risk but no new authority or availability regression is introduced by this range.

Verification: the dispatch reports all four full-tier shards green in run 47463798194; `git diff --check e0983e23..6c22bdcd` passed; and the source/diff audit above was performed at full head `6c22bdcdbfe317aec61ad14332a4f212f487b491`.
