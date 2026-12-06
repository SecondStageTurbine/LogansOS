<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 673 RETURN: lost-keys second narrow re-check (Atlas)

Reviewed `claude/lost-keys-fix` at `706950335a1a32f0dc3a4611825a2c41c88eb4bd`, range `85a0bb6a8..706950335` (four commits). Read the relay-650 dispatch and relay-672 RETURN. This RETURN follows relay 673's explicit branch/file instructions. All source references below are at the reviewed head. RAG health at `127.0.0.1:8404` refused connection; used direct reads. No QEMU run is claimed.

**CLOSED for the relay-672 open input-queue-overflow item, with the explicitly documented exclusions.** The actual 33-pair counterexample now fails the oracle. This does not certify arbitrary delivery after a client receives an event, or turn the excluded security discards into witnessed delivery.

## (a) Every input-queue key eviction is counted: CLOSED

`kernel/src/atrium/input_queue_logic.rs:106-121` returns `EvictedKey` for a legacy key eviction. In the current policy, coalescing operates on pointer motion (133-147) or generated repeats (149-163); motion eviction (177-179) and superseded-transition eviction (185-187, 212-225) remove pointer events only. The remaining overflow removal returns `EvictedKey` (188-201). Incoming motion/wheel rejection never removes an older key. Eviction of either a press or a release counts; the new count is key **events**, not just presses, which is conservative for the zero requirement.

All production `InputQueue` enqueue calls are in `kernel/src/atrium/focus.rs`: direct routing selects current/legacy policy at 404-408 and calls `note_key_eviction` at 409; the device stage enqueues at 438 and counts at 439; the shared route enqueue selects current/legacy at 575-579 and counts at 580. Flush uses that shared helper at 561-563; pointer record mint/forward callers also use the helper. No enqueue site bypasses the counter. `note_key_eviction` increments the global atomic at 461-464; closing a route cannot erase it. Stage contention retains the batch (531-534), so no contention drop is being misclassified as a queue eviction.

The session-end report is `kernel/src/test_harness.rs:5184-5193`. `tools/xtask/src/login_scenarios.rs:767-782` requires all three numbers, `sent == decoded`, and `evicted == 0`. The loop at 2013-2026 applies it to both boots while retaining the readiness and no-exhaustion checks.

## (b) Exclusions and this script: CLOSED within the stated scope

Each listed exclusion is an intentional policy, rather than an overflow escape hatch:

- **Epoch-mismatched batch:** `focus.rs:161-169,434-436,544-546` prevents input decoded for the previous owner from reaching a new owner. Normal activation changes the epoch under the delivery lock (213-224); flush checks and transfers under that lock. `PERMISSION1/2` (`login_scenarios.rs:243-478`) wait for the relevant view/client/picker markers before sending the next turn's ordinary input. The picker marker follows activation, both queue discards, and painting (`userland/neo-init/src/desktop_session/permission.rs:1078-1095`). Its route is restored before returning the permission decision (1171-1186). There is no scripted ordinary command deliberately spanning that focus transfer.
- **Stale-epoch repeat:** `focus.rs:479-496` rejects an autorepeat belonging to the former owner. The physical down transition has already been counted separately (`kernel/src/drivers/usb/hid_keyboard.rs:308-315`); software repeats are generated separately at 365-370. Rejecting one does not hide a missing scripted non-modifier down transition.
- **Input crossing a lock:** `focus.rs:988-1002,1053-1062` invalidates old queues at unlock; `try_recv` also rechecks the lock after popping (290-299). This prevents pre-lock input replay. The script waits for command-armed markers before sending Super+L, sends passwords after the lock prompt or the explicit behind-lock probe/ack results, and waits for unlock/client completion before the next ordinary command. The lock's activation/discard precedes its prompt (`userland/neo-init/src/desktop_session/lock.rs:355-379,385-417`); unlock's swap/discard precedes its marker (526-588). No required ordinary press is intentionally left in an old client queue across a lock.
- **SAK:** the script expressly sends Super+L and Super+Escape (`login_scenarios.rs:300,313,319,385,432,454`, among others). These presses are intentionally diverted, not delivered as text: `hid_keyboard.rs:313-332` counts the down transition first, then latches the command; `kernel/src/atrium/sak_logic.rs:88-104` swallows its release too. Thus the exclusion does occur in this script. It does not conceal a lost command/text press: the command uses the separate latch, and the scenario requires its focus/lock effects. A literal claim that every sent event reaches a focus queue would be false for these chords.
- **No active route:** `focus.rs:396-400,551-557` discards input when nobody owns the keyboard. This prevents replay into a later owner. The script waits for login prompts, session/view markers and Arthur's output; it does not type ordinary commands during client teardown or before route creation. The destroy leg waits for exit, unlock, then types Home's next intent (`login_scenarios.rs:466-475`).
- **Client handoff discard:** the WM drains old turn input (`userland/neo-init/src/desktop_session.rs:7909-7926`); Arthur drains before acknowledging a new intent (`userland/neo-arthur/src/main.rs:1829-1843`, `showcase_surface.rs:272-284`). The script waits for Arthur's `line=hi` before its next command (249,354,429,475), and for the picker's post-discard marker before answering. It does not use those queues as storage for the next turn during a handoff.
- **Motion/button policy:** `input_queue_logic.rs:133-147,177-187,212-225` merges/removes pointer events, not keys. A pointer button event that really evicts a key takes the `EvictedKey` branch and is counted. This exclusion cannot hide key overflow.

These conclusions concern the script's required ordinary presses and its intentional SAK actions. Releases left at a handoff may be discarded by design. The excluded paths remain real ways to discard input if input is sent at a different time; finite script pauses alone are not a general delivery proof. The narrowed coverage/exclusion comments at `login_scenarios.rs:744-760` and `tools/xtask/src/main.rs:19444-19452` now expose that limitation instead of asserting arbitrary end-to-end delivery. The legacy direct producer's contention drop (`focus.rs:378-384`) also remains outside overflow telemetry; the normal HID path uses staging (`hid_keyboard.rs:338-344`).

## (c) Actual 33-pair repro fails: CLOSED

Executed a temporary host harness against the reviewed `BootKeyEventDecoder`, `InputEventV1`, and `InputQueue` source modules. It alternates `[0,0,4,0,0,0,0,0]` and `[0;8]` 33 times, counts decoded presses at the production increment point, enqueues every event into capacity 64 without draining, then drains/counts delivered presses. The harness copies the reviewed counter/helper and `keys_witness`/number parser verbatim; it is not a kernel integration run.

Both current and legacy queue policies produced:

```text
sent=33 decoded=33 delivered_presses=32 evicted_events=2
oracle=Err("xtask sent 33 key(s), the guest decoded 33 press(es), input queues evicted 2 key(s)")
```

The two evicted events are one press and its release. Equality alone still passes, but the combined oracle rejects the run. This executes the actual queue/decoder counterexample, in addition to the checked-in synthetic `33/33/1` witness test.

`cargo test -p xtask keys_witness_tests -- --nocapture`: **5 passed**, including `a_key_evicted_after_decode_fails`, `a_key_lost_before_decode_fails`, `a_missing_count_fails`, `every_key_sent_decoded_and_kept_passes`, and the existing last-count parser test (`login_scenarios.rs:3386-3436`). No production source was edited.

## (d) Earlier three commits unchanged by rebase: CLOSED

Executed `git range-diff f39439a97..596a0c156 85a0bb6a8..86b733974`:

```text
1:  76ecd41e1 = 1:  e7ffb2023 Arthur writes each log line in one piece
2:  df576a322 = 2:  be832fc07 USB keyboard: 48 report slots, a 256-TRB event ring, no lost keys
3:  596a0c156 = 3:  86b733974 Lost keys, Atlas 670: flush Arthur's line at exit; count keys end to end
```

All three earlier patches are unchanged. `706950335` is the fourth, additive correction reviewed above.
