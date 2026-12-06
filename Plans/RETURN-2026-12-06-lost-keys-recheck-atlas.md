<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 672 RETURN: lost-keys narrow re-check (Atlas)

Reviewed `origin/claude/lost-keys-fix` at `596a0c156a4591720e401a97461997f94a070903`, range `f39439a97..596a0c156`. Read the relay-650 dispatch and my relay-670 RETURN. References below are to the reviewed head, not this docs branch. RAG health at `127.0.0.1:8404` refused connection; used direct source reads. No QEMU run is claimed.

## (3), exit coverage and panic safety: CLOSED

`userland/neo-arthur/src/main.rs:531-535` defines the local `sys_exit`, flushing before the sole remaining `libneo::sys_exit` call. All explicit exits in Arthur's source resolve to it: `_start` at 526, probe exits at 644 and 669, model-state exit at 719, lock-probe exit 48 at 1856, exits at 1988 and 2046, and panic exit 253 at 6702. No direct exit bypass remains. The flush and the assembler share the `arthur-real-brain-boot` feature guard; builds without that guard have no held assembler line to flush.

`userland/neo-arthur/src/log_line_logic.rs:44-48` emits a nonempty partial line in exactly one callback and clears it; empty flushes emit nothing. `main.rs:2177-2187` acquires the same busy guard as the writer and invokes that flush with one `sys_write`.

The panic skip at `main.rs:2179-2180` is appropriate: while busy, the interrupted logger can hold a live mutable reference to the `UnsafeCell` contents (`main.rs:2166-2169`), so obtaining a second mutable reference in the panic handler would be unsafe. The guarded code has no reachable Rust panic with valid assembler state: `push` keeps `len` within its 512-byte invariant (`log_line_logic.rs:31-38`), and its write callback calls the non-panicking raw syscall wrapper (`userland/libneo/src/lib.rs:1118-1120`). A panic elsewhere finds busy clear and flushes. A hypothetical panic inside a write never resumes that write after the exit; the justification is avoiding unsafe re-entry, not expecting the interrupted write to finish. No line that this handler can safely access is skipped in the reviewed single-threaded path.

## (4), counter semantics and oracle: original gap CLOSED; requested universal guarantee OPEN

The original relay-670 counterexample is covered: losing a non-modifier press before HID decoding now reduces the guest total even when fewer than 48 report slots completed. `kernel/src/drivers/usb/hid_keyboard.rs:308-315` counts decoded down transitions; `kernel/src/test_harness.rs:5181-5188` prints the boot's total after the login session returns. `tools/xtask/src/main.rs:19323` resets the script's thread-local total; 19886-19899 increments once per keyboard command, excluding mouse and other special commands. Serial close/reset paths append it at 19343-19346 and 19419-19424 via 19449-19454. `tools/xtask/src/login_scenarios.rs:747-760` requires both numbers and equality, and 1989-2002 applies equality plus the existing readiness/no-exhaustion checks to both boots. No pump-gap bound is needed.

The units agree for these scripts: one physical non-modifier down transition per HMP sendkey. Shift/Meta/etc. occupy the report modifier byte, not the six key slots (`kernel/src/drivers/usb/hid_logic.rs:105-116,145-169`); the shifted mappings and Super chords still name one non-modifier (`tools/xtask/src/main.rs:19843-19844,19941-19971`). Key-up events have `pressed=false` and do not increment. Repeated identical held-key reports produce no additional transition; software autorepeat is delivered separately at `hid_keyboard.rs:365-370`, outside the increment. These exclusions make the no-loss totals comparable; they also mean the count is not a witness for every modifier/release event or generated repeat.

**OPEN for check (c)'s stronger statement that a dropped key always changes equality.** The increment is before SAK filtering and staging (`hid_keyboard.rs:313-343`), not at WM/Arthur consumption. A later queue drop leaves the guest count unchanged. The actual input queue can evict an older key at `kernel/src/atrium/input_queue_logic.rs:188-201`; `kernel/src/atrium/focus.rs:533-555` records that drop without adjusting `KEY_PRESSES`. Thus the comments claiming a key lost "anywhere" is caught (`tools/xtask/src/login_scenarios.rs:1985-1986`, `tools/xtask/src/main.rs:19447`) exceed the witness's coverage. This is a limitation of the new oracle, not evidence that downstream loss caused the original incident.

Concrete executed counterexample using the reviewed decoder and queue modules: decode and enqueue 33 complete `a` press/release pairs without draining the real 64-entry `InputQueue`. Increment the witness at the driver's actual point, before enqueue. Result: `sent=33 decoded=33 delivered_presses=32 evicted_events=2`. Equality passes despite one lost press. Reproduce with `BootKeyEventDecoder::decode_report`, alternating `[0,0,4,0,0,0,0,0]` and `[0;8]` 33 times, feeding every event into `InputQueue::with_capacity(64)`, then drain and count `KEY_PRESSED`. The temporary host harness used the source modules directly; no production code was changed.

To close the stronger requirement, add a delivery/drop witness covering the downstream path (with explicit treatment of intended SAK/focus discards), and a negative test where this eviction makes the oracle fail. Alternatively, explicitly scope the acceptance claim to missing non-modifier down transitions before decoding; the original relay-670 FAIL (4) is closed under that scope. Aggregate press equality alone cannot establish arbitrary end-to-end delivery or modifier/release integrity.

## (d), rebase preservation: CLOSED

Executed `git range-diff 2d6acb313^..bcab3afad f39439a97..df576a322`:

```text
1:  2d6acb313 = 1:  76ecd41e1 Arthur writes each log line in one piece
2:  bcab3afad = 2:  df576a322 USB keyboard: 48 report slots, a 256-TRB event ring, no lost keys
```

Both earlier patches are unchanged by the rebase; `596a0c156` is the third, corrective commit.

## Validation and result

- `cargo test -p arthur-logic-tests log_line_tests -- --nocapture`: 4 passed, including `a_line_in_progress_is_written_at_exit` (`tools/arthur-logic-tests/src/lib.rs:2996`).
- `cargo test -p xtask the_last_count_is_read -- --nocapture`: 1 passed (`tools/xtask/src/login_scenarios.rs:3367`).
- Temporary direct-module host harness: reproduced the equal-count downstream loss above; also verified modifier-only report + shifted press + duplicate held report + release yields exactly one press.

**Overall: OPEN against the full relay-672 wording of (c).** Both original relay-670 failures are corrected within their original scope; exit coverage and the rebase check pass. The remaining issue is the stronger claim that equality proves no key was dropped anywhere along delivery.
