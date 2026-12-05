<!-- SPDX-License-Identifier: CC-BY-4.0 -->
This is the security read for #138.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #138 round-6 security re-check (Chad)

Reviewed `be80493e` on `claude/ot125-a0a-actions-image-a`, including fix range `6c22bdcd..be80493e`, against my round-5 security RETURN.

## 1. Super+L locks and draws first with the yield or destroy reply owed — PASS

The new common `arthur_reply::settle` retries the one owed reply and, while it remains owed, calls its `between` closure (`userland/neo-init/src/desktop_session.rs:1681-1710`). Image A's closure serves `lock::service` before the pointer and yields (`desktop_session.rs:2081-2103`); the client-table closure continues the other clients' turns and then serves input, whose first operation is `lock::service` (`desktop_session.rs:3632-3659, 3669-3685`). The ordinary session loop also takes no next Arthur request while his reply is owed (`desktop_session.rs:2417-2431`). Thus neither delayed ack parks the WM or bypasses lock service.

Both regression legs require the drawn lock before Arthur takes the delayed reply. In the yield leg, the required serial order is `ack hold armed`, `LOCK locked`, `LOCK prompt=password`, then Arthur's yield completion (`tools/xtask/src/login_scenarios.rs:1598-1608`). In the destroy leg it is `ack hold armed`, `LOCK locked`, `LOCK prompt=password`, `destroy acked`, then Arthur's exit (`login_scenarios.rs:1901-1910`). `LOCK prompt=password` is emitted only after `show` has painted the lock frame (`userland/neo-init/src/desktop_session/lock.rs:339-374`), so these are draw-order assertions, not merely lock-latch assertions. Reverting the fix would strand image A in Home's resume or its exit wait before those legs complete.

## 2. Arthur gains no session action or input while locked — PASS

Receiving the already-authorized yield/destroy reply while locked does not open another Arthur turn. The owed-reply rule blocks receipt of a subsequent request, and the two successful continuations leave the request loop: yield enters Home and `home::resume` requires the unforgeable `Settled` value (`desktop_session.rs:2872-2949, 7041-7049`); destroy settles before image A's exit wait, which also consumes `Settled` (`desktop_session.rs:2993-3046, 2116-2126`). On Arthur's side, yield blocks on the session intent immediately after its reply, while destroy returns only so Arthur can exit (`userland/neo-arthur/src/showcase_surface.rs:339-383`; `userland/neo-arthur/src/main.rs:1471-1487`). The probe's visible ack/exit during the lock is therefore completion of the terminal operation, not a new action.

Input and display isolation are unchanged. The lock transition marks `LOCKED`, revokes any lent permission cap, activates the WM focus, and discards its queued keys (`userland/neo-init/src/desktop_session/lock.rs:307-336`). While that state is set, non-lock composition and presents return without touching the screen (`userland/neo-init/src/desktop_session.rs:1064-1072, 1191-1195`), and route changes remain deferred to unlock (`desktop_session/lock.rs:211-225`). The range adds only test-gated ack holds and the test-gated continuation to a new Arthur; it does not weaken those production boundaries.

Verification at the exact head: `git diff --check 6c22bdcd..be80493e` passed; `cargo test -p xtask product_image_pairs_arthur_actions` passed 1/1. The dispatch's full-tier run `47484708606` was still reported in progress, so I do not claim a completed full-tier result here.
