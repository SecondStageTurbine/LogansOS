This is the security read for #138.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #138 security re-check 2 (Chad)

Reviewed `d1456dd4` on `claude/ot125-a0a-actions-image-a`, including fix range `58cd087b..d1456dd4`, against my previous security RETURN.

## 1. Revoke-on-lock is structural — PASS

There is one transition that sets `LOCKED` true, `lock_input`, and it calls `permission::on_lock` immediately after the store and before the route, paint, or any caller can continue (`userland/neo-init/src/desktop_session/lock.rs:311-328`). Both scene-capable `service` and scene-less `guard_input` reach that same transition (`lock.rs:268-304`). `on_lock` atomically takes the currently lent cap and revokes its derivation graph (`userland/neo-init/src/desktop_session/permission.rs:223-234`); `Session::lend` publishes the cap to that hook before retaining it in the ordinary session fields (`permission.rs:130-138`). Thus this no longer depends on a later loop pass.

My concrete prior input is covered: retain the old read cap, queue an `OP_PERMISSION` with the one-byte path `ff`, then press Super+L. The lock transition revokes first; only afterward can `decide` turn the byte into `Refusal::Encoding` (`permission.rs:568-580, 672-675`). The QEMU witness requires the revoke line before `LOCK locked`, records the encoding refusal, and requires the later read through the old cap to be negative (`tools/xtask/src/login_scenarios.rs:1515-1524`).

## 2. Lock during reply/path/lend — PASS for authority; host proof is sufficient

Every retry in the `atrium-apps` reply/path/lend route serves input and therefore the lock (`userland/neo-init/src/desktop_session.rs:3382-3397, 3535-3547, 3486-3492`). At the grant step, `may_grant` requires both an unlocked screen and the same still-published cap (`userland/neo-init/src/desktop_session/permission.rs:236-241`); the decision state machine rechecks that predicate on each attempt to send the decision, sends `N` on failure, and never calls the grant (`userland/libneo/src/atrium_lend.rs:107-145`). Once `G` has been sent, the actual grant is performed without a `between` callback that could engage the lock (`userland/neo-init/src/desktop_session.rs:3437-3457`). Therefore a lock that has engaged anywhere from the picker return through the last pre-decision retry prevents the grant.

The host tests do prove this ordering property: they cover a lock while waiting for `R`, a lock while the decision byte is not ready, the no-retry interval from `G` to the grant, and a defensive failure if a grant incorrectly asks for such a retry (`tools/atrium-logic-tests/src/lend_kats.rs:242-332`). The focused `lend_kats::decided` run passed 4/4. A QEMU leg is not needed for this state-machine property. The stated boot cannot reliably drive this interleaving because image A does not enable the try-based `atrium-apps` route (`tools/xtask/src/main.rs:9503-9531`) and can instead block in its rendezvous handshake. That image-A availability consequence is item 5, not an authority-after-engagement failure.

## 3. Every permission refusal is recorded — PASS

`decide` represents every refusal as `Decision::Refuse`; `serve` has the single exit that calls `refuse`, and `refuse` emits both the serial reason and the NAL1 record before constructing the answer (`userland/neo-init/src/desktop_session/permission.rs:561-615, 632-647`). The non-UTF-8 path is preserved as printable `?` and goes through `Refusal::Encoding` (`permission.rs:617-630, 672-675`). The remaining early returns in `decide` all return either a `Refusal` or the non-refusal undo/lend decisions (`permission.rs:679-800`). The exhaustive refusal table assigns all eleven variants a record and line (`userland/picker-core/src/refusal.rs:31-104`), while the structural xtask fails a new direct-return bypass (`tools/xtask/src/main.rs:30900-30946`). The focused picker-core and xtask recorder tests passed.

## 4. Decision byte as a complete security boundary — FAIL

The authority half passes: `N` is a terminal WM choice with no grant (`userland/neo-init/src/desktop_session.rs:5163-5176`), and Arthur accepts only `G` or `N`, returns denial immediately on `N`, and calls `sys_recv_grant` only after `G` (`userland/neo-arthur/src/showcase_surface.rs:1272-1289`). A malicious Arthur cannot obtain a cap after an `N`.

The availability and whole-session clauses do not hold in image A. Its non-`atrium-apps` `lend_decided` uses blocking `sys_send` for `O`, `N`, and `G`, and blocking `sys_grant` (`desktop_session.rs:5160-5176`). Concrete stall: request an allowed action, then never receive the `O`; the WM remains in the first `sys_send` indefinitely. Concrete session-ending input: receive `O`, send `R`, let the lock make `may` false, then close the surface instead of receiving `N`; the failed `N` send makes `permission::lend` false (`userland/neo-init/src/desktop_session/permission.rs:813-828`), which becomes fault 35 (`desktop_session.rs:2486-2495`), and without `atrium-apps` that fault returns from the WM session (`desktop_session.rs:2655-2660`). The normal delivered-`N` case correctly keeps the session alive, but a misbehaving Arthur can still stall it or force this image's whole-session failure.

## 5. Stalling Arthur can delay the lock indefinitely — FAIL; pre-ship blocker

Yes, indefinitely. Image A's feature list includes `arthur-actions` but not `atrium-apps` (`tools/xtask/src/main.rs:9503-9531`), so its reply send is blocking (`userland/neo-init/src/desktop_session.rs:3133-3145`) and its permission lend begins with blocking `sys_send(O)` (`desktop_session.rs:5153-5161`). If Arthur requests a permission and then never receives that reply, picked path, or `O`, the WM never returns to `lock::service`; there is no deadline in those image-A operations. Super+L's kernel route may stop further client input, but the WM does not execute `lock_input`, revoke the outstanding permission cap, or present the lock screen until Arthur answers (`userland/neo-init/src/desktop_session/lock.rs:268-336`). The idle lock is delayed on the same path.

This must be fixed before image A ships. An untrusted Arthur can otherwise indefinitely suppress completion of an explicit security action. The fix should give image A the bounded/try-based reply, path, and lend behavior already used by `atrium-apps`, or an equivalent deadline with lock service; treating it as a follow-up would ship a client-controlled lock-availability failure.

## 6. Nothing weakened in the fix range — PASS

I found no weakening in `58cd087b..d1456dd4`. The range moves revocation into the lock transition, adds the pre-grant decision, centralizes refusal recording, corrects the undo-record bound, and extends its witnesses. Items 4-5 are the pre-existing image-A blocking/containment design left outside this fix range, not a regression introduced by it.

Focused verification at `d1456dd4`: `cargo test -p atrium-logic-tests lend_kats::decided` passed 4/4; `cargo test -p picker-core every_refusal_leaves_a_record_and_a_line` passed 1/1; `cargo test -p xtask every_permission_refusal_goes_through_the_recorder` passed 1/1; `git diff --check 58cd087b..d1456dd4` passed.
