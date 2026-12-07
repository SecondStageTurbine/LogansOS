<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: one token on Arthur's yield and the WM's hold (follow-up to relay 728, item 3)

Status: design note, no code. By Seat D. To be agreed with Seat J, who owns the session and Home paths these lines
come from, before anything is built. Landing mode is on; this is branch-only.

## The problem

The ordered-checks fixes (`backup/ordered-checks-fix` @ `d57633305`, cleared by relay 728) no longer order Arthur's
`DESKTOP arthur yield focus=home held=true` against the WM's hold lines. The two print in either order: Arthur after
`OP_YIELD_FOCUS` returns, and the WM after it sends the reply. The checks tie them by count instead (`yields_answered`):
at least one yield, and at least one `DESKTOP home hold client=arthur focus=wm-home` per yield.

That count can't say which hold answers which yield. The WM also holds when the user goes back from the Lens view to
Home (`lens::choose`, `desktop_session.rs` 11019; Seat J's correction, not a chip). That hold can repeat any number of
times within one yield, so a missing yield-caused hold can be hidden by a Lens-back one. Relay 728 accepted the count as an interim guard. This note is the exact tie.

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
     - the return from the Lens view: `Hold::LensBack`, from `lens::choose` at 11019.

     Those are its only two callers on main and on Seat J's branches. The stale-front fix and H2 add none.
   - It prints the reason on its existing line: `DESKTOP home hold client=arthur focus=wm-home req=<id>` or
     `... via=lens-back`.
   - The `view switch=hold` lines (`log_stale`, `log_residue`) are unchanged: they are the hold's present, and the
     hold line names the cause once.
3. **xtask.** `yields_answered` becomes `yields_paired`, which pairs within one Arthur session: from his start to the
   WM's `session end`, since request ids restart per surface. Within a session:
   - every Arthur `yield ... req=N` has exactly one WM `home hold ... req=N`;
   - every WM `hold ... req=N` has its yield;
   - a `via=lens-back` hold must follow a `req=` hold within the same yield, before the next resume.

   Each process's own order stays as the split sequences check it now. A hold for an id Arthur never sent, a yield
   with no hold, or two holds for one yield fails by name.

## What it doesn't change

- No new syscall. No wire change: `request_id` is already in every request header.
- No change to what the WM or Arthur does, only to two log lines and one function's return value.
- The kill-switch question doesn't arise: these are boot-test lines (`desktop-session-boot-test`) and stage-B log
  lines, not behaviour.

## Seat J's answers (2026-12-07, checked on main `968cfc5b1` and their three WM branches)

1. **Conflicts.** Textual only, and waiting is right.
   - #206 adds `park_rule::drop_pending(..., b"yield")` (and `apps::drop_latched`) in the `OP_YIELD_FOCUS` arm,
     just before `home::hold`.
   - The stale-front fix sets `apps.front = ARTHUR` in the same arm and at `home::resume`.
   - H2 (designed, not built) will pass `&mut Apps` through `home::hold`. If this lands first, H2 rebases onto it, and
     the two parameters don't overlap in meaning.
2. **Callers.** Exactly two: the yield arm (with `header.request_id` in scope) and `lens::choose`. The second is the
   return from the Lens view, hence `via=lens-back` above.
3. **Request id, not a counter.**
   - A counter drifts on the paths that matter: a refused yield (a status reply, no hold, Arthur exits), and an Arthur
     restart within a session.
   - The checker pairs within one Arthur session.
   - On the `desktop-actions-probe` `HOLD_ACK` path (`showcase_surface.rs` 369-384), the yield line is still printed by
     the caller after `recv_reply` returns. Only `ack hold armed op=yield` comes before the reply, which is the same
     order as the plain path. Checked.

## Order of work

1. Seat J's answers (above).
2. After #206 and the stale-front fix land: one PR touching neo-arthur (`yield_focus`'s return, two log sites),
   neo-init (`home::hold`'s reason, one log line) and xtask (`yields_paired` and its host tests, replacing
   `yields_answered`).

   It is kernel-free and userland-only. The gate tier is quick unless `gate-plan` says otherwise. Cross-family
   review applies.
