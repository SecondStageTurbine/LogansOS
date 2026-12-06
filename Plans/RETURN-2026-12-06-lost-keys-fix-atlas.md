<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 670 RETURN: lost-keys fix review (Atlas)

Reviewed `claude/lost-keys-fix` at `bcab3afad` (range `0edce3809..bcab3afad`). This is a code review of the requested changes; I did not run the QEMU login scenario.

## Checks

1. **PASS — ring arithmetic and ERST/dequeue.** `hid_keyboard.rs:26-36,273-277,285-291,340,355` posts 48 of the 63 usable transfer-ring entries (64 TRBs less the link TRB) and only maps the slot back to a new transfer after taking its routed completion. `xhci.rs:79-88,722-740` uses the full 4096-byte page as 256 event TRBs and programs that count in the ERST; the stated 48 keyboard + 16 mouse + 4 CDC-ECM completions total 68, below the event ring's 255 usable entries. `xhci_ring_logic.rs:310-340` keeps consumer length, wrap, cycle state and dequeue generic; `xhci.rs:866-918` advances the consumer and writes ERDP from that dequeue. No off-by-one or premature transfer-slot reuse found.

2. **PASS — bounded multi-pass drain.** `hid_keyboard.rs:34-36,280-281` requests four passes. `xhci.rs:1017-1025` bounds each pass at `ISR_EVENT_CAP` (16), stops when a pass drains fewer than 16 and never iterates beyond the supplied count. With 68 simultaneous events, this invocation can leave up to four events for the next pump, but they remain owned by the event ring and are not discarded. The 48 keyboard completions fit the endpoint queue cap of 64 (`xhci.rs:70-73`); the mouse and CDC events route to their own queues. Existing deliberate handling of non-transfer event types and full endpoint queues is unchanged.

3. **FAIL — line assembler is bounded and writes completed lines atomically, but does not flush on exit.** `log_line_logic.rs:12-45` caps pending data at 512 bytes and emits on newline or a full buffer. `main.rs:2150-2163` preserves fragments until then. However `_start` calls `sys_exit(run())` directly (`main.rs:525-528`), and there is no finalizer that emits `LineAssembler`'s pending bytes. Any log path that exits before its next newline loses that partial line. The new host tests (`tools/arthur-logic-tests/src/lib.rs`, `log_line_tests`) cover WM interleaving, multiple lines and oversized lines, but not exit flushing.

4. **FAIL — current oracle can miss the stated recurrence.** The login scenario checks the ready line with `report_slots=48` and rejects `report slots exhausted` (`tools/xtask/src/login_scenarios.rs:1956-1970`). The latter is incremented only when one pump takes at least all 48 completions (`hid_keyboard.rs:388-407`, especially the `taken >= REPORT_SLOTS` condition). A long IF=0 gap can fill QEMU's smaller keyboard event queue and drop keys before 48 completions exist, so the no-exhaustion assertion does not rule out the failure mechanism. The `pump gap max mcycles=` line (`hid_keyboard.rs:449-461`) makes a long gap observable after a later pump, but the oracle does not require or assert it. The scripted permission scenario's functional expected output can catch losses in its particular run, but these discriminator assertions alone do not establish that a recurrence would be detected.

5. **PASS — no unrelated weakening found.** The diff is confined to Arthur log assembly, USB keyboard/event-ring capacity and drain behavior, and the `login_arthur_permission` oracle. The existing bounded ISR cap, endpoint queue cap, decoder/routing logic and permission scenario checks remain in place. The reentrant logger fallback (`main.rs:2150-2156`) is a direct write as documented; the code says Arthur logs from one thread, so I found no in-scope concurrent caller that exercises it.

## Result

**OPEN.** Checks 3 and 4 need correction before the requested close condition is met: flush the assembler before each process exit, and make the scenario assert a witness that covers long-pump-gap queue loss (or otherwise directly witness dropped input). The review did not execute the runtime scenario, so no QEMU result is claimed.
