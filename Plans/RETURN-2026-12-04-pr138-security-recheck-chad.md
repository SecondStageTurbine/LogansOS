This is the security read for #138.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #138 security re-check (Chad)

Reviewed `33d916fa` on `claude/ot125-a0a-actions-image-a`, including fix range `d3165b0b..33d916fa`, against my relay-459 RETURN.

## 1. Item 3 — PASS

Arthur's suggestion now reaches neither a hidden listing nor a hidden picked path. `picker_core::valid_path` requires every component below `/neofs/` to be nonempty and not dot-leading, at `userland/picker-core/src/lib.rs:140-158`; `split_suggestion` refuses the suggestion before deriving the directory to list, at `userland/picker-core/src/lib.rs:167-176`; and the WM applies that same predicate again to the picked path before `derive`, at `userland/neo-init/src/desktop_session/permission.rs:611-625`. Thus `/neofs/.arthur/memory/`, `/neofs/.private/secret.txt`, and `/neofs/docs/.x/y` are refused, while an ordinary path such as `/neofs/docs/a.txt` may be listed and lent. The focused cases are at `userland/picker-core/src/tests.rs:300-346`.

## 2. Item 5, cap already out at lock — FAIL

The normal quiet-client case now works: the outer turn checks immediately after its lock service at `userland/neo-init/src/desktop_session.rs:2071-2081`, and the inner poll checks at the top of every pass at `userland/neo-init/src/desktop_session.rs:2089-2095`; `revoke_if_locked` revokes the cap graph and consumes `lent_for` at `userland/neo-init/src/desktop_session/permission.rs:728-743`. The scenario demonstrates `LOCK locked`, the revoke, and a later negative read at `tools/xtask/src/login_scenarios.rs:1489-1496`.

The placement does not cover every path, however. In one inner pass the check at `desktop_session.rs:2095` runs *before* the lock can engage in `lock::service` at `desktop_session.rs:2124`; that same pass can then take an already-queued Arthur request at `desktop_session.rs:2140-2144` and leave the loop without another revoke check. A concrete adversarial input is: retain a previously lent read cap; queue an `OP_PERMISSION` whose one-byte path is `ff`; then have the owner press Super+L. The lock engages at `:2124`, the queued request is taken at `:2141`, and the non-UTF-8 refusal returns at `userland/neo-init/src/desktop_session/permission.rs:524-525`, before the old cap is revoked at `:565-566`. Reply settlement can service/yield to Arthur while that cap is still live (`desktop_session.rs:2423-2450`). Arthur can therefore use the old cap after lock engagement and before the next poll pass. The shipped scenario only covers the no-request, 25-second hold (`userland/neo-arthur/src/desktop_actions.rs:282-305`).

## 3. Item 5 continued, picker-to-lend lock check — FAIL

The new check correctly refuses a lock that engaged while the picker itself was returning: `userland/neo-init/src/desktop_session/permission.rs:604-609`. It does not guard the actual lend. `serve` records the cap in the session at `permission.rs:679-685`, then the caller sends the reply, settles Arthur, sends the picked path, and only finally lends at `userland/neo-init/src/desktop_session.rs:2423-2484`. Each retry services the lock at `desktop_session.rs:3382-3397`; the lend retry additionally yields at `desktop_session.rs:3459-3464`, but neither path has access to `permissions` or calls `revoke_if_locked`.

Concrete input: after the owner picks, a malicious Arthur delays one of the reply/path/lend handshake steps; the owner presses Super+L during that retry; Arthur then completes the channel handshake. The lock is serviced, but the flow proceeds to `sys_try_grant` at `desktop_session.rs:3444-3448` with no post-lock authority check. The cap can therefore be lent while locked. What must be refused is the grant once `lock::locked()` becomes true anywhere between the picker result and `sys_try_grant`.

## 4. Item 6, refused write must not create an undoable record — PASS

Before the lend log, the snapshot is encoded only as `State::Pending` at `userland/neo-init/src/desktop_session/permission.rs:180-197`; it becomes `Armed` only after the allowed/lent log append succeeds, at `permission.rs:655-677`. `undo` accepts only an armed record at `permission.rs:235-240`. Therefore every refusal after the snapshot (log append failure or failure to read/arm the pending record) may leave a pending WM record, but leaves no replayable undo record and lends no cap. An `undo` after the no-log refusal restores nothing; the QEMU expectation is at `tools/xtask/src/login_scenarios.rs:1446-1455`.

## 5. Item 7, complete refusal/effect recording and fail-closed undo — FAIL

The named omissions are fixed: incomplete path and intent requests call `note(REFUSED, ...)` at `userland/neo-init/src/desktop_session/permission.rs:478-496`; a wrong request surface is recorded at `permission.rs:511-522`; and a wrong-surface DONE calls the recorder at `userland/neo-init/src/desktop_session.rs:2498-2506` and `permission.rs:746-749`.

But not every refusal is recorded. Concrete input: a valid `OP_PERMISSION` header for this surface with `path_len=1`, followed by the byte `ff`. UTF-8 conversion fails and returns `STATUS_PERMISSION_PATH` directly at `permission.rs:524-525`, with no `note`. Arthur gets a refusal that has no NAL1 refusal record.

Undo itself is now fail-closed: it first persists `State::Used`, then requires the `UNDONE` log append, and only then restores the file at `permission.rs:242-269`. A used-marker write failure restores nothing; a log failure restores nothing and attempts to re-arm; a successful restore leaves the record used, so it cannot be replayed. The remaining unrecorded malformed-path refusal is why the item as a whole fails.

## 6. My three observations

1. **Lock between picker and lend: not fully handled; unacceptable.** The check at `permission.rs:604-609` covers the picker-return boundary, but the asynchronous reply/path/lend interval at `desktop_session.rs:2423-2484` can itself service a new lock without revoking or aborting the cap, as item 3 above describes.
2. **Used-marker failure: handled; acceptable.** `undo` writes Used before either its effect log or the restore (`permission.rs:242-269`), so the old bytes cannot be restored when the marker write fails and a completed restore cannot replay.
3. **Arthur failure delays the WM root revoke: unchanged, but acceptable for this image.** Arthur is contained and killed at `userland/neo-init/src/desktop_session.rs:2661-2680`; the permission root is revoked only at whole-session cleanup at `desktop_session.rs:2718-2720`. The dead Arthur has no process in which to use a descendant, and no other client is given it, so retaining the WM root until bounded cleanup is not an image-A authority leak.

## 7. Nothing weakened in the fix range — PASS

I found no weakening in `d3165b0b..33d916fa`. The range tightens path validation, snapshot reads/state, refusal logging, lock revocation, and product feature pairing; the two lock failures above are incomplete enforcement at existing asynchronous boundaries, and the UTF-8 logging failure is an omitted refusal path, not a newly weakened one.

Focused checks at `33d916fa`: `cargo test -p picker-core` passed 19/19; `cargo test -p xtask product_image_pairs_arthur_actions` passed 1/1; `git diff --check d3165b0b..33d916fa` passed.
