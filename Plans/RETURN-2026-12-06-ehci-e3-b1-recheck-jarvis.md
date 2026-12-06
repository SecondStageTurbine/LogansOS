<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 661: EHCI E3 B1 re-check (Jarvis)

Dispatch: `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`,
supplemented by relay 661 in `Plans/RELAY-QUEUE.md`. RETURN branch:
`codex/ehci-e3-b1-recheck-jarvis`. Reviewed #170's
`claude/ot123-ehci-e3`, range `8e10f5c4..0675e70a3` only. All source references
below are at `0675e70a33fcd6401019663d0ef7390f77ab2de8`.

**B1 — CLOSED. Both relay-656 holes close; an unconfirmed clear blocks later
submissions through that TT.**

1. **Final-status error recovery: CLOSED.** `control_end` separates queue reset
   from TT recovery: `recover_tt = split && (reset_queue || any_error)`
   (`kernel/src/drivers/usb/ehci_logic.rs:419`). For the original input,
   full-speed device 7 behind single-TT hub 1, EP0 SET_CONFIGURATION(1), a
   retired status token `QTD_HALTED | QTD_XACTERR` decodes as transaction error
   (`ehci_logic.rs:249`). `Queue::pop` advances the tail even for that retired
   error (`kernel/src/drivers/usb/ehci.rs:742`), and `Device::control` records it
   in `result` (`ehci.rs:940`). The driver supplies that error to `control_end`
   and calls recovery independently of reset (`ehci.rs:948`, `ehci.rs:957`).
   Thus `finished=true`, `in_flight=0`, `any_error=true` now clears the TT before
   returning the error, with no unnecessary queue reset.

2. **Both control directions: CLOSED.** `tt_clear_values` ignores setup
   direction for control and returns OUT then IN; device 7 EP0 produces exactly
   `[0x0070, 0x8070]` (`kernel/src/drivers/usb/hub_logic.rs:455`). Bulk retains
   its single direction. `clear_tt_all` uses non-short-circuit Boolean `&=`:
   every request runs, and success requires every request to succeed
   (`hub_logic.rs:479`). Each request's acceptance is the actual transport
   result (`hub_logic.rs:446`). Production recovery sends the entire returned
   slice and permanently blocks the controller/hub key if any clear fails
   (`kernel/src/drivers/usb/ehci.rs:1408`, `ehci.rs:1416`). An OUT-only accepting
   hub can no longer leave the IN buffer uncleared while reporting recovery.

**TT reuse guard: PASS for the reviewed recovery paths.** HubRef routes clears
to the registered parent on the matching controller (`ehci.rs:1368`); missing
parent, stall, timeout or other request error cannot count as confirmation.
Subsequent control submission checks the blocked key before posting any qTD
(`ehci.rs:888`), and pipe submission does likewise (`ehci.rs:1127`). The key
is controller plus hub, so siblings sharing the single TT are covered; no
unblock operation exists, and table saturation blocks every TT
(`kernel/src/drivers/usb/ehci_logic.rs:450`, `ehci_logic.rs:460`). Bulk requeue
still invokes recovery after successful reset (`ehci.rs:1147`). If control
exits before recovery because reset fails, reset has stopped the controller
(`ehci.rs:763`); later control and pipe submissions also require a healthy
controller (`ehci.rs:885`, `ehci.rs:1124`). No new bypass was introduced in
this range. This narrow verdict does not reopen the separately reviewed E1
controller lifecycle/concurrency work.

**Validation.** Extracted pinned source blobs under `/tmp/jarvis-relay661`.
Compiled the host suite with installed `nightly-2026-04-16`, using
`rustc --edition=2024 --test tools/ehci-logic-tests/src/lib.rs`: **52 passed**.
The three new KATs are the final-status recovery test
(`tools/ehci-logic-tests/src/lib.rs:922`), control-direction values
(`tools/ehci-logic-tests/src/hub_tests.rs:527`), and required acceptance of both
clears (`hub_tests.rs:563`). Mutating only the temporary helper to the old
`recover_tt: split && reset_queue` rule gives **51 passed / 1 failed**, exactly
the final-status KAT. Restored the pinned helper afterward.

Also adapted the relay-656 control-flow reproducer to extract this head's
`Device::control`, `Queue::pop` and `recover_tt` verbatim, mounting the real
logic modules with recording hub transport, memory-backed DMA and substituted
queue submission/reset/wait primitives. Exercised status XACTERR and active
status timeout against four hub responses each: both accepted, OUT only, IN
only, neither accepted. **All eight cases pass assertions:** both clears are
sent even when the first fails; status-error recovery resets zero times,
timeout recovery once; only acceptance of both leaves the TT unblocked. In
each of the six failure cases a following control request returns
`translator blocked (CLEAR_TT_BUFFER failed)` without advancing the queue head
or issuing another clear. Pipe refusal is verified by source inspection above.

These are host/control-flow checks, not a physical TT run; no QEMU or 80E3
acceptance is claimed. RAG health at `127.0.0.1:8404` was unavailable (curl exit
7); used pinned file reads and Git diffs. Documentation-only RETURN; no
close-gate run and no disk reclaim, as dispatched.
