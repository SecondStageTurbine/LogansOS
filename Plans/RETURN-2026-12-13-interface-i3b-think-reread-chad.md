<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 858 — I3b presence THINK narrow re-read

Reviewed `docs/THINK-2026-12-13-interface-i3b-presence-live.md` at `2a5ae80dd` on
`claude/ot127-i3b-think`, not a later branch tip. This is a narrow re-read of relay 846's items 3, 5, 6 and 7.
Design read only; no build or tests were run. No implementation claims are verified here.

## 3. `SYS_INSPECT` v2 byte oracle — CLOSED

`docs/THINK-2026-12-13-interface-i3b-presence-live.md:87-96` defines consecutive fields covering offsets 0-67,
then explicit `_align` bytes 68-71, `decoded` at 72-79, `infer_phase` at 80-83, and `_pad` at 84-87. Its
example at `:98-101` gives the values independently of the struct. Rebuilding little-endian bytes from those
values yields the v1 record at `:103-111`: version 1; state 1; pid 7; exit 0; thread count 2; handle count 9;
channel count 3; network count 0; name length 6; `arthur` followed by 26 zero bytes. That is exactly 68 bytes.
For v2, changing only the version to 2 and appending four zero alignment bytes, `08 07 06 05 04 03 02 01`,
`02 00 00 00`, and four zero padding bytes yields exactly the 88 bytes at `:113-122`. The table makes both
padding regions explicit; there are no implicit bytes in either accepted record. `:64-67` accepts exactly 68
or 88 bytes and rejects every other size with `EINVAL`, so no larger buffer is treated as v2.

## 5. Kill-switch tests — CLOSED

`docs/THINK-2026-12-13-interface-i3b-presence-live.md:165-174` names both off-mode tests and specifies concrete
assertions. `inspect_progress_off` runs generation with the feature disabled and then checks a v2 read has zero
progress and phase, zero padding, and an unchanged v1 result for a process whose counts did not change. This
checks the externally observable off contract across generation and both ABI sizes. `presence_progress_off_is_i3b0`
compares the target sequence frame by frame against I3b-0 on the same recorded WM events with zero progress, so
it detects any earlier or higher progress-driven target in off mode. Together these are adequate design-level
discriminators for the kill-switch. They are proposed test specifications; I did not run them.

## 6. Prior-art dates — OPEN

`docs/THINK-2026-12-13-interface-i3b-presence-live.md:218-237` dates the survey check as 2026-12-13. The
llama.cpp row has a dated release and explicitly says it is **undated at a SHA** (`:229-232`); the Linux row
likewise says **undated at a SHA** (`:229,233`). Nothing is claimed as borrowed code (`:220-221,235-237`).
The Apple row (`:225,229-230`) is described as a shipped product with “nothing to date,” but it does not give a
checkable date or mark the item “undated at a SHA.” Since the checklist asks for each row to be dated where
checkable and marked otherwise, that row remains incomplete even though the design borrows nothing. No other
prior-art concern remains from relay 846.

## 7. J.c. stand-in — CLOSED

`docs/THINK-2026-12-13-interface-i3b-presence-live.md:26-27,46-47,239-247` identifies the endpoint as the
surface the current turn most recently opened, specifically its newest Workfield member, and explicitly limits
the claim to a stand-in for the surface Arthur touches. I see no remaining problem with that labelled proxy;
it does not claim to establish focus or actual input. The stated later move to an action-record-named window
also preserves a clear seam. This accepts the PM's interim stand-in, not a claim that it is the actual focused
window.

## Earlier passes

Relay 846's items 1, 2 and 4 remain as returned: the measurement sources and counter authority/cost analysis,
and the rejected alternatives, were not reopened in this narrow re-read. Its item 7 is addressed above.

Cleanup: no throwaway worktree or build output was created for this relay; nothing was removed.
