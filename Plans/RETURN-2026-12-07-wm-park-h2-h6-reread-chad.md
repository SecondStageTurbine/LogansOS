<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 753, Chad — WM park H2/H6 narrow re-read

Reviewed `docs/NOTE-2026-12-07-wm-park-h2-h6.md` as it stands at
`0035598f5`, against `userland/neo-init/src/desktop_session.rs` at
`8816fa61a` and the kernel at `968cfc5b1`.

## Results

1. **PASS — H2 item 1, OpenWith refuses before READY.** The note's exchange
   and refusal description in “OpenWith behind Home” (§H2, lines 146–161)
   match the broker: `apps::turns` calls `open_with::take` for Files at
   `desktop_session.rs:5792–5804`; `take` reads the name and checks the ask,
   then sends `OPEN_WITH_READY` at `:6697` and only afterwards calls
   `recv_grant` at `:6705`. Thus a behind-Home refusal before READY cannot
   receive a grant. `STATUS_OPEN_WITH_LAUNCH` is the stated immediate refusal
   status; no ask is retained for a later launch.

2. **PASS — H2 item 2, Arthur is the recorded front during the hold, and
   end does not hand off in that state.** The proposed Yield assignment and
   no-handoff behavior are clear in §H2 “The front” (lines 163–179); the
   behind-Home `end` rule is also explicit in “The shape I propose” (lines
   183–186). In the current code, `end` calls `fall_back` when
   `apps.front == index` (`desktop_session.rs:6465–6472`), and `fall_back`
   can call `switch` (`:6237–6260`), so the proposed mode must suppress that
   path after setting `apps.front = ARTHUR` at Yield. Concrete pre-fix stale
   front path: Arthur has Esc queued; the user presses Super+Tab to client X;
   the WM processes that switch before reading Arthur's queued Yield. X then
   remains recorded as front across Home and the resume. The note names this
   race at lines 165–168 and provides the corrective Yield assignment.

3. **PASS — H2 item 5, one hold exercises the hold side and the serve/refuse
   side.** §H2 “The scenario” (lines 207–229) puts the probe and Files in the
   same multi-second Home hold. It checks commits and reap, OpenWith refusal
   and status 44 with no READY/grant/launch, Super+Tab, a chip-area click and
   keys reaching Home only, then Arthur as front and a single whole-view
   repaint after resume. The flood leg also checks Home key echo latency.
   Each has a stated observable failure condition, including leaked client
   key/route/front logs and a late reply/reap.

4. **PASS — H6 items 6 and 7, four gates and table rows match the kernel.**
   §H6 “Which kernels serve the SAK wait” and its table (lines 37–58) cover
   the latch (`atrium-sak`), `SYS_WAIT_ANY` (`wait-multiplex`), the
   `WAIT_KIND_SAK` arm (`atrium-pointer-forward`) plus input-system authority,
   and the take syscall (`atrium-pointer-forward`) plus routing and
   authority. At kernel `968cfc5b1`, the latch feature dependencies are in
   `kernel/Cargo.toml:1100–1125`; `SYS_WAIT_ANY` declaration/dispatch are
   gated by `wait-multiplex` (`syscall.rs:383–384,1480–1481`); its SAK arm is
   gated by `atrium-pointer-forward` inside the wait-multiplex scan and calls
   `caller_holds_input_system` (`syscall.rs:7193–7238`); and the SAK take
   declaration, dispatch and implementation are gated by
   `atrium-pointer-forward`, with routing and authority checks
   (`syscall.rs:372–374,1470–1471,10600–10608`). The authority helper returns
   `EPERM` when absent (`:10510–10517`), while an unknown item arm returns
   `EINVAL` (`:7238`). The scan calls read-only `sak_pending`
   (`focus.rs:812–816`); `take_sak` clears it (`:818–821`).

   Row checks: without `atrium-sak`, no latch and the SAK item is invalid;
   with `sak-lock` alone, the latch fills but the unavailable SAK arm is
   invalid and take is unavailable; with pointer-forward but no authority,
   SAK wait and take fail `EPERM`; with pointer-forward, wait-multiplex and
   authority, the wait is answered and take works; without wait-multiplex,
   `SYS_WAIT_ANY` is absent even though take works. `desktop` includes
   `wait-multiplex` (`Cargo.toml:264–276`). The rule is probe once, add the
   SAK item in every park if answered, otherwise have no keyboard lock, and
   log that path once (§H6 rule, lines 69–84). No polling shortcut remains.

5. **PASS — H6 amendment cleanup and the Home pass bound.** The amended
   `f7d6eb510..bfc0e9a62` 50 ms degraded-path tick is not prescribed by the
   revision. The only remaining “50 ms tick” mention at §H6 lines 60–62
   explicitly says it is dropped; rule 3 says there is no tick or polling
   (lines 76–78). The final Home bound at §H2 lines 194–203 caps work at one
   request per client plus a small total per pass with rotating start slot,
   while Home consumes and repaints input between turns. This is consistent
   with the item 4 pass: it preserves a finite amount of client work before
   the next Home input check, and queued requests remain level-triggered for
   later passes.

No failure found; no concrete failing sequence applies to the revised note.
