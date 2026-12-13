<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 941 — I4b Lens spring note re-check

Reviewed the note at `claude/ot127-i4b-think` commit `71ea96762` (the requested range is `a69783c18..71ea96762`) against `origin/main` commit `48af30ffd`. This was a docs-only review; I made no code changes.

## 2 — OPEN (§3.4)

The no-new-park-reason approach fits `Scene::park`: it takes an absolute deadline and applies the lock deadline with `min` at `userland/neo-init/src/desktop_session.rs:470-502`. The session loop computes its busy/app/latch deadline before calling it at `:2944-2974`; Home and Lens view park at `:8611-8619` and `:11090-11098`. Those paths can include another bound without adding a park reason. However, the note does not account for every loop that serves the scene: `poll_control` loops on `EAGAIN`, calls `serve_wait(scene)`, then spins; `serve_wait` calls lock service and pointer handling, but neither parks nor steps a spring (`userland/neo-init/src/desktop_session.rs:7340-7356,7362-7378`).

Concrete sequence: a Lens spring is moving while a client control reply is pending; the control receive returns `EAGAIN` repeatedly. `poll_control` keeps running `serve_wait` and spinning without calling `lens_spring_tick`, so no next-frame deadline can help and the spring never advances until the client replies. The design needs to cut before that wait or step the spring from that service loop. Also, `origin/main` has no `presence_deadline`, `presence_tick`, or presence park witness (verified by source search), so the claimed combined invariant with the presence-light deadline cannot be checked against this main.

## 3 — CLOSED (§3.2)

The table defines both directions from rest and while moving, with logical `lens_shown` selecting the target; repeated requests matching the logical state are no-ops. The note explicitly defines bloom → Esc → bloom as retargets from the current scale and velocity, with a fresh `T` for the new session. It also says a failed bloom present hides the Lens and cuts to rest at 0, matching main's failure fallback in `userland/neo-init/src/desktop_session.rs:11150-11170`. I found no undefined endpoint among the requested sequences. Main's `show_lens` and failure behavior are at `:11150-11170`; the spring retargeting itself remains proposed, not implemented.

## 4 — OPEN (§3.3)

The note enumerates the cut-before-mutation paths, defines cut-then-draw order, and requires fresh composition at either rest endpoint. Its backstop is incomplete for the current painting paths: window-view Workfield damage does not go through `repaint_chrome` and is not a client present. `workfield::sync` directly paints the base and calls `present(false, ...)` at `userland/neo-init/src/desktop_session.rs:11302-11325`; the ordinary Lens repaint also directly paints the base in window view at `:11176-11190`. Thus a path that misses the table can mutate intersecting Lens pixels without either proposed backstop seeing it.

Concrete sequence: while a spring is moving, a Workfield member is removed and its sync damage intersects the Lens bounds. In window view, `workfield::sync` paints those pixels directly and presents them; the `repaint_chrome` guard is bypassed. The backstop needs to cover this path (or route it through a guarded repaint) for the “table misses a path” guarantee to hold.

## 8 — CLOSED (§§3.5, 6a)

The proposed tick guard tests both locked and lock-requested state before drawing, cuts and draws nothing when either applies, and prevents starting while locked. The lock-input path is also specified to cut first. The scenario asserts that the next spring event after the hold is the lock cut, with no frame line between the hold and `LOCK locked` or while locked (`§6a`). This closes the described between-pass window at the design level. Main's lock service runs before input in the Lens loop (`userland/neo-init/src/desktop_session.rs:11079-11084`), and composition suppresses non-lock output while locked (`:1169-1174`); the requested latch-aware guard is a proposed addition.

## 7 — CLOSED (§6)

The scenario explicitly fails if any motion takes more than 60 frames to rest, if it rests only by the 600-frame guard, or if the session ends without logging rest. That includes never logging rest. The separate wall-time report does not weaken this frame bound.

## Commands and execution

Read the note at the requested commit and the source from `origin/main`; no build, test, or QEMU run was requested or performed. The local semantic-search service was unavailable, so I used direct file reads. No throwaway worktree or build output was created or removed.
