<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 571 — OT-61 S3b narrow re-check (Janus)

**Result: PASS.** Reviewed `b5f6201d..2e988c51`, head
`2e988c517c5b81669eb0b8390b2596f4c33cd663` on
`origin/claude/ot61-s3b-click-main`, against relay 480's
`51c6cff4..e5678790`. All source line references below are at the reviewed head.

1. **PASS — CP-53 row and probe discriminator.** The new row describes the real
   holder-death hazard, including CP-52's press-without-release case
   (`docs/THINK-2026-12-04-ot61-s3b-click-input-path.md:108`). The route focus's
   destructor clears `POINTER_ROUTE_ID` (`kernel/src/atrium/focus.rs:871`), while
   the client's separate focus survives. `di1_forward` drops the route and checks
   that kind-2 reports reach the client (`kernel/src/test_harness.rs:30760`).
   The WM holds its channel until the probe exits
   (`userland/neo-worker/src/click_wm.rs:198`); kernel `try_recv` returns `EPIPE`
   for a closed peer (`kernel/src/ipc/mod.rs:321`). The probe polls that channel,
   reports closure and the received events, sets `wm_gone`, and breaks immediately
   (`userland/script-closure-probe/src/script_click.rs:233`). Check 9 requires
   both `one_click_at` and `!wm_gone` (`:291`); a failed check exits with its code
   (`userland/script-closure-probe/src/host.rs:53`). Thus a WM dying after the
   press fails check 9, rather than silently accepting a stuck press.

   **Guard-removal check:** compiled a temporary host harness using the exact
   channel-poll block and check-9 predicate extracted from the reviewed source,
   plus its unchanged `click_logic.rs`; only channel results were mocked.
   `WouldBlock` plus Down/Up at (50,50) passed. `BrokenPipe` with Down alone or
   Down/Up failed the predicate. The completed pair is the distinguishing input:
   removing the poll block, or separately removing `&& !wm_gone`, caused the
   assertion that a dead WM must be rejected to fail (Rust exit 101). Original
   harness exited 0. This verifies predicate sensitivity, not process teardown
   end to end. The deliberate WM-kill scenario remains explicitly deferred by
   the PM (`docs/THINK-2026-12-04-ot61-s3b-click-input-path.md:128`); the normal
   happy-path scenario alone does not exercise that failure. Minor documentation
   drift: the row's `test_harness.rs:30637-30645` citation should now point to
   `:30760-30768`; the named fallback test exists and its assertion is intact.

2. **PASS — HMP move to `0xC0`.** `HMP_F2` owns `0xBC`, and
   `HMP_TO_CLICK_POINT` owns `0xC0` (`tools/xtask/src/main.rs:19185`, `:19190`).
   The sole click sender uses the constant, followed by press/release bytes
   (`:2646`); its scenario selects HMP transport (`:18657`). The receiver uses
   the same constant to select `mouse_move 50 50` (`:19326`). The transport takes
   a byte slice and forwards it directly (`:19022`); `write_hmp_keys` iterates
   `u8` values and dispatches specials without an upper-byte cap (`:19331`).
   Its capture reservation is only `0x97..0x9C`, so it does not intercept `0xC0`.

   A temporary compiled harness used the exact HMP special/key functions and
   constants: `0xC0` produced the move, `0xBC` produced `sendkey f2`, and all 256
   byte values passed the key/control non-overlap assertion. An independent
   reservation enumeration checked 85 unique control/capture bytes, including
   literal match arms and the five capture slots. `HMP_CAPTURES` is a count;
   `HMP_UP` names the existing literal `0x83` Up message, not a second message.
   No two distinct HMP messages share a byte. Exact-symbol inspection found
   only the declaration, sender and receiver for `HMP_TO_CLICK_POINT`.

3. **PASS — Otherwise the original S3b diff is identical.** Ran
   `git range-diff 51c6cff4..e5678790 b5f6201d..2e988c51` and separately compared
   every added **and removed** line from `git diff --unified=0` for all 15 paths.
   The first five rebased commits, ending at `3444d6a35`, match the old range
   after precisely two normalizations: the HMP constant's `0xBC` to `0xC0`
   change, and the adjacent `#[cfg(test)]` insertion placement around
   `mod s3b_click_tests`. Both modules remain test-only (`tools/xtask/src/main.rs:102`).
   Range-diff shows only unrelated surrounding context for the neo-worker
   feature list. The three remaining commits are fully accounted for:
   `dee46a381` adds the CP-53 row, channel guard and matching check-9 text in
   xtask; `7790ef417` records the deferred kill leg; `2e988c517` corrects a
   harness line citation. No other S3b behavior changed.

**Verification scope:** source/range comparison and temporary extracted-source
host checks only. RAG health at `http://127.0.0.1:8404/health` returned connection
refused; direct reads used instead. This RETURN is docs-only. No close-gate run,
QEMU/full-tier run, or disk reclaim was performed.
