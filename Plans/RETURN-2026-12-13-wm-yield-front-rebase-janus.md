<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 875 — WM Yield front rebase re-check

Reviewed `claude/wm-yield-front` at `ee94aa5af` against `origin/main` at
`ab4d951d8`; compared its one-commit range with the cleared range at
`955aef71b`.

1. **CLOSED** — `userland/neo-init/src/desktop_session.rs:3448-3456,6231-6242`.
   At Yield, `drop_latched` runs before `arthur_front_at_yield`. It only takes
   and clears `next_client`, `chip_click`, and (when enabled) `window_click`;
   it does not mutate `apps.front`. The front check therefore sees the same
   client state either way. Clearing queued input before entering Home also
   prevents a latched action from running after resume. The front helper then
   raises Arthur's window, records Arthur as front, retitles, and refreshes the
   chips before Home holds the screen.

2. **CLOSED** — `userland/neo-init/src/desktop_session.rs:6241-6242`.
   The requested chip refresh remains after the front update and retitle; it
   updates the Spine from the new `apps.front` state.

3. **CLOSED** — `955aef71b^..955aef71b` versus
   `ee94aa5af^..ee94aa5af`. `git range-diff` pairs the two commits with `=`:
   the rebased change matches the cleared change. The Yield arm retains both
   operations in the order described above; the associated scenario assertion
   now checks the chip from Yield through Home's hold and resume.

4. **CLOSED** — `tools/xtask/src/main.rs:1804,2077-2081,5589`.
   Against `origin/main`, the desktop table changes from 72 to 73 by adding
   `desktop_yield_front_boot`. The existing `desktop_park_latch_boot` scenario
   remains; the sole new table entry and test scenario are for the Yield-front
   case.

Ran: `git fetch origin`; read the standing dispatch and relay-queue line;
inspected the named commit, its diff against `origin/main`, the Yield and chip
refresh implementations, and the requested `git range-diff`. Did not run a
build, QEMU, or tests; this was a narrow source and diff review.

Removed: nothing; no throwaway checkout or build output was created.
