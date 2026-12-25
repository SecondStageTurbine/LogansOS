<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 1022 — print-sites narrow re-check

Reviewed exactly `e2f368895..8f038099a10417b5c094dc3b218a21ca6c6e08be`
on `claude/print-sites-build`; the fetched tip equals that head. The range
is one commit and the six files named in the dispatch. References below
are to that head. Re-read my relay-1016 RETURN and the standing dispatch.

**Result: OPEN.** The TX and accelerator control defects, reversed-replay
defect, reduced mouse recovery leg, and documentation placement/packaging
points close. Two obligations remain: the previously requested exact
event/principal checking is incomplete (9c below), and checklist item 4's
source-file print-under-lock check and matching coverage list are absent
(12 below). No production regression was demonstrated. I cannot clear
the build for its PR against this checklist.

My previous numbering is retained for the earlier findings and passes.

1. **PASS still holds — replay after unlock on returning paths.** The
   admission implementation is byte-identical across this range.
   `kernel/src/ai/admission.rs:462` declares the recorder before the guard
   at :463; returning paths release the guard before replay, then flush
   at :507. `cancel_pid` does the same at :577, :578 and :605. Capacity,
   counting and one omission summary remain at :180, :218 and :239.
   Panic-abort still does not unwind: all records belonging to a stranded
   invocation, including its omission summary, can be lost. The retained
   `submit_and_park` DEFERRED print at :393, the deliberate test-control
   print at :214, and panic diagnostics remain the previously stated
   exceptions; no new blanket claim about all lock-held printing is made.

2. **PASS still holds — trace allocation order.** Unchanged
   `kernel/src/ai/admission.rs:117`, :121 and the producers at :285, :299,
   :376, :393, :482, :496 and :595 allocate under QUEUES. Numbers remain
   unique and consecutive before wrap in decision order, with no promise
   of consecutive or ordered wire output. NEXT_SEQ at :110 is unchanged.

3. **PASS still holds — bounded recorder storage.** Unchanged
   `kernel/src/ai/admission.rs:188` retains the computed roughly 352-byte
   object estimate, independent of queue size, with no new recursion.
   Caller paths and stacks were byte-compared unchanged: cancellation
   callers in `kernel/src/sched/process.rs:5804` and :6362, stack sizes in
   `kernel/src/sched/thread.rs:58`, :65 and :492, and fault-stack selection
   in `kernel/src/arch/x86_64/idt.rs:283`. This remains source reasoning,
   not a measured frame size or worst-case stack watermark.

4. **PASS still holds — shared throttle and first-class entitlement.**
   `kernel/src/drivers/console/serial_logic.rs:65` retains the atomic
   seen-bit claim and :77 the saturating repeat budget. The implementation
   is unchanged. My seven serial-logic host tests passed, including the
   contention and saturation checks. The prior exhausted-budget racing
   schedule still gives the one clear-bit observer its New entitlement;
   another CPU cannot spend it, although a fatal stop can prevent printing.

5. **PASS still holds — handling and counters independent of printing.**
   Keyboard, ECM, accelerator and serial production files are byte-identical
   across the range. Mouse changes only a doc comment (11 below).
   `kernel/src/drivers/usb/hid_keyboard.rs:365`, :378;
   `kernel/src/drivers/usb/hid_mouse.rs:320`, :333;
   `kernel/src/drivers/usb/cdc_ecm.rs:655`, :671, :707, :721; and
   `kernel/src/drivers/accel/virtio_accel.rs:779` retain their original
   counter, repost, recycle and completion behavior. New lists are included
   only by the cfg-gated test injection module and host tests
   (`kernel/src/test_harness.rs:22965`, :22986;
   `tools/xtask/src/main.rs:35917`, :35923).

6. **PASS still holds — accelerator result and bounded classes.**
   Unchanged `kernel/src/drivers/accel/virtio_accel.rs:760`, :766 and :813
   use the actual driver ok for both caller result and print stream;
   :1260 retains five known failure statuses, malformed and unknown;
   :1275 retains independent success/failure budgets. Host replay here
   exercises these injection shapes, not a physical or emulated device.

7. **PASS still holds, with previous evidence limits — off mode and
   executable attributes.** The separate accessor impl remains at the
   end of `kernel/src/sync/switch_mutex.rs:313`, cfg-gated at :316, with
   all preceding source unchanged. The disabled admission functions at
   `kernel/src/ai/admission.rs:513` and :610 are unchanged. No executable
   attribute is displaced by this range. The two earlier rustdoc blemishes
   are **CLOSED**: the pointer-reader comment now belongs to its function
   (`kernel/src/drivers/usb/hid_mouse.rs:345`), and F7/R1-4 comments are
   restored immediately before `serial_b0_transcripts`
   (`tools/xtask/src/main.rs:33104`). Image-A byte equality against B0
   remains the seat's prior result; I did not rebuild or hash kernel ELFs.

8. **PASS still holds — explicit product tradeoff.** Both features remain
   in `tools/xtask/src/main.rs:9878`. The unchanged production code still
   trades bounded repeat diagnostics and per-call admission detail after
   eight events for shorter admission lock holds and less repeated output.
   New USB codes and bounded accelerator failure classes retain first-print
   entitlement. Raw unknown statuses share a class; later ones can vanish.
   First occurrences and allowed repeats still print under device locks.
   The earlier +1,792 text-byte result remains seat-reported, not remeasured.

9. **Earlier FAIL item, re-checked point by point:**

   a. **CLOSED — TX every-line discriminator.** The shared TX list is now
      `4` twelve times, then `6` (`kernel/src/test_completion_lists.rs:23`).
      Normal output has nine code-4 details, one suppression and one code-6
      detail; the bypass emits twelve code-4 details and no suppression.
      The oracle now expects the former (`tools/xtask/src/main.rs:23826`).
      I ran the host replay at :36082: normal passes and both controls fail
      for TX and all six other legs. The separate test at :36103 confirms
      code 6 is absent with the new-code rule off.

   b. **CLOSED — all three accelerator rule-off discriminators.** After
      twelve successes, each list spends the failure budget on ten status-1
      completions, then injects status 4, malformed `(0, +1 length)`, or
      unknown 256 followed by 257 (`kernel/src/test_completion_lists.rs:27`,
      :34, :39, :45). The leg's new class now requires the bitmap rule.
      The actual-throttle host tests at `tools/xtask/src/main.rs:36082`,
      :36103 and :36121 all passed. The updated line expectations at :23839
      distinguish all three normal/rule-off pairs. Guest result checks
      still require the first twelve Complete and all injected completions
      Failed, with exact totals 23 or 24
      (`kernel/src/test_harness.rs:23250`, :23275, :23285).
      No accelerator guest leg or guest control was run by me.

   c. **CLOSED for reversed replay; OPEN for the requested exact expected
      event kinds/principals.** `tools/xtask/src/main.rs:23987` now rejects
      seq 6 followed by 5; :23990 checks WITHDRAWN in reported withdrawal
      ranges and :24005 bounds omissions to legs/withdrawals. I ran
      `admission_after_lock_rejects_reversed_replay` (:33070): its baseline
      passes and its three mutations are rejected. The SMP fixture remains
      exempt from wire ordering, as required.

      The earlier RETURN also requested exact expected event kinds and
      principals. The non-SMP branch still ignores principals and checks
      kinds only in withdrawal ranges (:23990, :24062). Concrete inputs
      tried: take `after_lock_transcript()` (:32989) and replace its
      `seq=5 infer principal=PID911 device=0x80000007 priority=0 ADMITTED`
      either with the same line using PID999, or with
      `seq=5 infer principal=PID911 device=0x80000007 WITHDRAWN — admitted principal gone`.
      My temporary host test called the actual checker on both complete
      modified transcripts; both returned `Ok(())`. Neither is the expected
      failed-wake admission of PID911. The helper starts at seq 1; an actual
      fixture's base can be translated without changing this result.
      This is a remaining test-oracle gap, not evidence of wrong production
      admission. Pin the expected kinds/principals and reject these inputs
      to complete the earlier requested coverage.

   d. **CLOSED — five fresh mouse events.**
      `kernel/src/test_harness.rs:23127` counts five separately consumed
      large negative moves and acknowledges the first four. The host waits
      for the empty-list barrier, then each acknowledgement before sending
      the next move (`tools/xtask/src/main.rs:3114`); byte 0x1a maps to
      `mouse_move -100 -100` at :20367. The prior small positive traffic
      cannot satisfy the check. THINK B.3 at
      `docs/THINK-2026-12-13-print-sites-followup.md:322` now agrees.
      Verified the handshake in source; did not run QEMU.

10. **PASS still holds; packaging note CLOSED.** The previously separate
    note now ships in the reviewed tree. Its CP-71/111/115/2/3/9/11 table
    is present at `docs/THINK-2026-12-13-print-sites-followup.md:360` and
    correctly retains panic loss, Copy payloads, stage-only replay,
    device-lock/DEFERRED exceptions and locked allocation. B.3 now describes
    the corrected lists and controls (:324, :328, :345), with an explicit
    host-versus-guest distinction. This is no new driver bringup or imported
    implementation needing a new external-source licence/date survey.

11. **CLOSED — mouse edit changes no product behavior.** It moves only
    one `///` line from ERROR_LINES to `try_read_pointer_event`
    (`kernel/src/drivers/usb/hid_mouse.rs:340`, :345). Removing that comment
    from both versions gives identical text; the function and all source
    lines from :349 onward are identical, preserving lock-call locations.
    This edit changes no kernel executable text by source semantics,
    whether product or test, throttle enabled or disabled. No binary
    comparison was run. For the six-file range overall, executable kernel
    changes are confined to neo-test builds: the harness module itself is
    cfg-gated (`kernel/src/main.rs:127`), with behavioral fixture changes
    for mouse, ECM TX and the three accelerator legs. Keyboard/RX lists
    retain their values. Host xtask also changes. I do not claim binary
    equality for other test kernels whose source-location metadata moves.

12. **OPEN — checklist item 4's host print-under-lock check is absent.**
    The new host logic at `tools/xtask/src/main.rs:23952` and :35918 checks
    supplied transcripts and replays completion lists; it does not scan
    source files or track live guards. The only gate-plan addition at
    `tools/xtask/src/gate_plan.rs:92` adds the shared list to full-alone
    classification; it is not a lock/print checker. The note's file reference
    at `docs/THINK-2026-12-13-print-sites-followup.md:328` describes shared
    injection data, and :337 describes seven-leg replay. There is no stated
    scanner coverage list to compare against an implementation.

    Concrete input tried in the disposable checkout: insert
    `crate::serial_println!("relay1022 print under QUEUES");` immediately
    after `let mut queues = QUEUES.lock();` in enabled `complete`
    (`kernel/src/ai/admission.rs:463`). Both admission host tests and all
    three completion-control host tests still pass. They do not read this
    source, and a bare print bypasses the admission event hook as well.
    This demonstrates the existing host checks cannot establish the
    requested property; it is not a claim about a scanner's covered file,
    since no such scanner or file list exists in this range. Mutation was
    removed. Supply the intended checker and documented coverage, or
    correct the dispatch if that obligation refers to a different build.

Validation: semantic-search health was unavailable; used direct reads and
exact searches. Independently byte-compared thirteen production/config/
caller files across the range and verified the mouse-only comment move.
Ran offline cargo tests: xtask completion_controls (3 passed), admission_
(2), completion_line_counts (1), gate_plan::tests (13), serial-logic-tests
(7), plus the temporary semantic probe (1, proving both accepted malformed
transcripts). Re-ran admission_/completion_controls with the temporary
under-lock print (5 passed, establishing the gap). Temporary source edits
were restored; the reviewed checkout was clean. Range whitespace checking
reports a trailing blank line at the note's EOF (:438), an editorial note.
No kernel/image build, QEMU, hardware, guest control, CI dispatch, close
gate or disk reclaim was run. Only this RETURN is committed.

Cleanup: after pushing, ran cargo clean in `.relay-1022-review`, removed that relay-created detached worktree and pruned its registration; temporary probes/mutations were restored or removed, no build output was created outside the worker folder, and pre-existing files/worktrees were left untouched.
