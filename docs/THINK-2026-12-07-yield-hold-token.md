<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: one token on Arthur's yield and the WM's hold (follow-up to relay 728, item 3)

Status: design note, no code. By Seat D. To be agreed with Seat J, who owns the session and Home paths these lines
come from, before anything is built. Landing mode is on; this is branch-only.

## The problem

The ordered-checks fixes (`backup/ordered-checks-fix` @ `d57633305`, cleared by relay 728) no longer order Arthur's
`DESKTOP arthur yield focus=home held=true` against the WM's hold lines. The two print in either order: Arthur after
`OP_YIELD_FOCUS` returns, and the WM after it sends the reply. The checks tie them by count instead (`yields_answered`):
at least one yield, and at least one `DESKTOP home hold client=arthur focus=wm-home` per yield.

That count can't say which hold answers which yield. Home also holds on its own, when a chip is chosen
(`desktop_session.rs` 11019, `home::hold` from Home's loop), so a missing yield-caused hold can be hidden by a
chip-caused one. Relay 728 accepted the count as an interim guard. This note is the exact tie.

## The token: the yield's own request id

The yield request already carries a token both sides hold, so no protocol change is needed:
- **Arthur mints it.** `ShowcaseSurface::yield_focus` takes `request_id = self.next_request_id()`
  (`neo-arthur/src/showcase_surface.rs` 367) and sends it in the request header.
- **The WM receives it.** The session loop's `OP_YIELD_FOCUS` arm has `header.request_id` when it sends the reply
  (`desktop_session.rs` 3404-3412) and then calls `home::hold`.

## What changes (when built)

1. **Arthur.**
   - `yield_focus` returns the id it sent: `Result<u64, i32>`, from `Result<(), i32>`.
   - Both yield log sites (`main.rs` 1562-1565 and 1614-1617) append it: `DESKTOP arthur yield focus=home held=true
     req=<id>`.
   - The line keeps its prefix, so every existing substring check still matches.
2. **WM.**
   - `home::hold` takes the reason it holds:
     - a yield: `Hold::Yield(request_id)`, from the session loop at 3445;
     - Home's own hold: `Hold::Home`, from 11019.
   - It prints the reason on its existing line: `DESKTOP home hold client=arthur focus=wm-home req=<id>` or
     `... via=home`.
   - The `view switch=hold` lines (`log_stale`, `log_residue`) are unchanged: they are the hold's present, and the
     hold line names the cause once.
3. **xtask.** `yields_answered` becomes `yields_paired`:
   - every Arthur `yield ... req=N` has exactly one WM `home hold ... req=N`;
   - every WM `hold ... req=N` has its yield;
   - a `via=home` hold needs no yield.

   Each process's own order stays as the split sequences check it now. A hold for an id Arthur never sent, a yield
   with no hold, or two holds for one yield fails by name.

## What it doesn't change

- No new syscall. No wire change: `request_id` is already in every request header.
- No change to what the WM or Arthur does, only to two log lines and one function's return value.
- The kill-switch question doesn't arise: these are boot-test lines (`desktop-session-boot-test`) and stage-B log
  lines, not behaviour.

## Questions for Seat J

1. **Conflicts with #206 and the stale-front fix.** `claude/wm-park-pending-work` (#206) adds
   `park_rule::drop_pending(scene, b"yield")` near the yield arm, and the pending stale-front-after-Yield fix touches
   the same path. Does threading a `Hold` reason through `home::hold` conflict with either? If so, should it wait until
   both land?
2. **Other callers.** Are there holds besides 3445 (a yield) and 11019 (Home's own)? Any added by your pending fix
   would need a reason too.
3. **Request id or counter.** Is the request id the right token? The alternative is a per-session yield counter, held
   by Arthur and the WM separately. It needs no signature change, but it can drift if a yield fails on one side.

## Order of work

1. Seat J's answers.
2. After #206 and the stale-front fix land: one PR touching neo-arthur (`yield_focus`'s return, two log sites),
   neo-init (`home::hold`'s reason, one log line) and xtask (`yields_paired` and its host tests, replacing
   `yields_answered`).

   It is kernel-free and userland-only. The gate tier is quick unless `gate-plan` says otherwise. Cross-family
   review applies.
