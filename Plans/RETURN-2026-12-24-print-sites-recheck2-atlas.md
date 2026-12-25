<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 1029 — print-sites second narrow re-check

Reviewed exactly `6dbb0c88a..c114d8d34e900b7509ee66733a53bca8d890cd2e`
on `claude/print-sites-build`; the fetched branch tip equals that head.
The range is one commit, changing only xtask and two documentation files;
there is no kernel change in this commit. All source references below are
to that head. Read the standing dispatch, relay 1029's queue line and my
relay-1022 RETURN. RETURN branch starts from `origin/main` at `ae97cb0cc`.

**Result: OPEN, item 9c.** Both original sequence-5 inputs are now refused,
and the new expected-event vector matches the fixture. However, an extra
printed event outside the reported range bypasses the comparison entirely.
The concrete input below still returns `Ok(())`. Items 1–8, 10 and 11 retain
their passes; both conflict resolutions preserve the reviewed behavior.
Item 12 is withdrawn and is not an objection. The build is not yet clear
for its PR because 9c remains open.

## 9c — original inputs CLOSED; complete event checking still OPEN

`tools/xtask/src/main.rs:24079` constructs the expected vector from the
fixture's actual PIDs and operations, checked against
`kernel/src/test_harness.rs:23660`: three exits events, nine events for
holder 910 and four failed wakes, eleven for holder 920 and five failed
wakes, nineteen for holder 930 and nine cancellations, and eighty-one for
holder 940 and forty cancellations. Total: 123 allocated numbers. The
vector includes omitted numbers without shifting subsequent events; the
baseline prints 88 event lines and omission counts 2, 1 and 32.

For events inside `lo..=hi`, `tools/xtask/src/main.rs:24154` now compares
both kind and principal with the vector at `seq - lo`. At :24210 it
requires the reported overall range to span exactly 123 numbers. This
works with a translated starting sequence as well as the helper's base 1.
The SMP checker retains its separate ordering rules.

I ran `cargo test --offline -p xtask admission_`: both tests passed.
`admission_after_lock_rejects_reversed_replay` at
`tools/xtask/src/main.rs:33572` accepts the baseline and now rejects both
of my original complete-transcript mutations, with these exact errors:

- Change seq 5's `ADMITTED PID911` to `ADMITTED PID999`: `seq 5 is ADMITTED PID999; the fixture makes ADMITTED PID911` (:33609).
- Change seq 5 to `WITHDRAWN PID911`: `seq 5 is WITHDRAWN PID911; the fixture makes ADMITTED PID911` (:33614).

The same passing test also rejects the seq-60 deferral assigned to PID940
instead of PID941 (:33622), the final clear leg extended to seq 124
(:33625), reversed seq 6/5, an omission outside its leg, and an admission
inside a withdrawal range.

**Remaining concrete input:** take `after_lock_transcript()` at
`tools/xtask/src/main.rs:33491` unchanged, and insert this event immediately
before its final `admission_traces: leg=clear seq=124..123` line:

```text
accel-sched: seq=124 infer principal=PID999 device=0x80000007 priority=0 ADMITTED
```

Leave all seven leg lines and the existing events and omissions unchanged.
This introduces an extra admission, for another principal, during the
fixture before its final clear-leg report; the fixture allocates no such
event. A temporary host test called the actual `check_admission_traces`
with this complete modified transcript and asserted its observed result:
`Ok(())`. The probe passed. Appending the same line after the baseline
also returned `Ok(())` in a separate probe run.

The event is parsed successfully, but the match guard at
`tools/xtask/src/main.rs:24150` accepts only events inside the reported
range. Seq 124 falls through to `_ => {}` at :24207, without expected-event,
order or duplicate checking. The length check at :24210 checks the leg
bounds, which remain 1..123; it does not count this extra printed event.
The caller at :24612 invokes this same checker. Thus it does not compare
*each printed event* with the fixture, and accepts more events than the
fixture generates. Reject unexpected events in this fixture's transcript
rather than silently ignoring them, and retain this input as a rejecting
test. This is a host-oracle gap, not evidence of a production admission
regression. The temporary probe was removed; no source change is returned.

## (a) Rebase conflicts — PASS

Ran `git range-diff e2f368895^..8f038099a c95c19380^..6dbb0c88a` and read
the old/new file differences. The first rebased patch differs only in
context for main's two new summary error increments; the second differs
only in the context where the completion-test module is appended.

The dispatch calls the ECM path `kernel/src/drivers/net/cdc_ecm.rs`; its
actual path in both trees is `kernel/src/drivers/usb/cdc_ecm.rs`.
At :658 and :709 the per-device error increment remains unconditional;
main's `SUMMARY_EP_ERRORS` increment follows at :659 and :710, before
the cfg-split print at :660 and :711. The print-throttle branches and their
classes are unchanged from the reviewed head. Compared with the old head,
this file also retains main's summary TX increment and summary accessor;
these are main's additions, not changes to the reviewed print gating,
recycling, reposting or per-device error counting. No counter is suppressed
with the print.

Both xtask modules survive: `forwards_paired_tests` at
`tools/xtask/src/main.rs:36508` and `completion_controls` at :36584.
Byte-compared the former module with the new main base (`c95c19380^`),
and the latter with `8f038099a`: each is identical. This confirms that
neither conflict resolution drops or changes the reviewed tests.

## (b) Earlier passes — each still holds

1. **PASS — replay after unlock on returning paths.**
   `kernel/src/ai/admission.rs` is byte-identical to `8f038099a`.
   Recorder-before-guard remains at :462/:463 and :577/:578; replay is
   `Traces::drop` at :233, and the completion flush follows the scope at
   :507. Fatal-abort loss, stage-only cancellation and the explicit
   DEFERRED/control exceptions remain as previously reviewed.
2. **PASS — trace allocation order.** Same unchanged file: separate
   `TRACE_SEQ` at :117, allocation at :122, with producers under QUEUES.
   The decisions retain unique consecutive numbers before wrap, without
   promising wire order across CPUs. `run_admission_traces` was separately
   byte-compared identical to the previously reviewed fixture.
3. **PASS — bounded recorder storage.** The eight-entry recorder remains
   at `kernel/src/ai/admission.rs:180` and :188, with no recursion or queue-
   sized storage. Cancellation calls remain at
   `kernel/src/sched/process.rs:5805` and :6363. Stack constants remain
   `kernel/src/sched/thread.rs:58` and :65; the fault-stack code in
   `kernel/src/arch/x86_64/idt.rs` is byte-identical. Main has unrelated
   scheduler/Thread additions; this is not a claim those entire files are
   unchanged. The roughly 352-byte recorder estimate remains source
   reasoning, not a measured frame or stack-watermark result.
4. **PASS — shared throttle and first-class entitlement.**
   `kernel/src/drivers/console/serial_logic.rs` and `serial.rs` are
   byte-identical. The seen-bit winner at `serial_logic.rs:67` owns the
   first-class print; repeat budgeting saturates at :81. All seven
   `serial-logic-tests` passed, including contention and saturation.
5. **PASS — handling and counters independent of printing.** Keyboard,
   mouse and accelerator files are byte-identical to `8f038099a`.
   ECM preserves unconditional counters and repost/recycle as detailed in
   (a), at `kernel/src/drivers/usb/cdc_ecm.rs:657`, :672, :708 and :723.
   Shared test lists are unchanged at `kernel/src/test_completion_lists.rs`.
6. **PASS — accelerator result and bounded failure classes.** Unchanged
   `kernel/src/drivers/accel/virtio_accel.rs:760` uses the actual driver
   `ok`; :784 counts completions independently; :815/:824 separate success
   and failure budgets; :1260 retains five known statuses, malformed and
   unknown. Host controls passed for all three accelerator legs. This
   remains injection-shape coverage, not device validation.
7. **PASS, retaining evidence limits — off mode and attributes.** The
   unchanged disabled functions remain at `kernel/src/ai/admission.rs:513`
   and :610. The test-only accessor still sits after all existing code at
   `kernel/src/sync/switch_mutex.rs:329`, gated at :332. Main's preceding
   lockdep additions are present; the accessor itself displaced no existing
   attribute. The corrected mouse doc comment remains at
   `kernel/src/drivers/usb/hid_mouse.rs:345`. ELF equality remains the
   seat's earlier result, not a fresh measurement against the rebased main.
8. **PASS — explicit product tradeoff.** Both features remain in the
   product feature list at `tools/xtask/src/main.rs:9990`. Unchanged
   production code and THINK B.2 at
   `docs/THINK-2026-12-13-print-sites-followup.md:278` retain bounded
   diagnostic loss and first occurrences/repeats under device locks. The
   previous text-growth figure remains seat-reported, not remeasured.
10. **PASS — note packaging and pitfall consultation.** The note ships in
    the reviewed tree. Its table at
    `docs/THINK-2026-12-13-print-sites-followup.md:373` covers
    CP-71/111/115/2/3/9/11, retaining fatal loss, Copy payloads, stage-only
    replay, the device-lock/DEFERRED exceptions and locked allocation.
    B.3 still distinguishes host replay from guest/device coverage. This
    host-oracle revision imports no implementation requiring a new external
    prior-art licence/date survey.
11. **CLOSED still — mouse comment edit.**
    `kernel/src/drivers/usb/hid_mouse.rs` is byte-identical to the already
    reviewed `8f038099a`, so the doc-comment move still changes no product
    or test executable behavior, throttle on or off. The guest
    `run_completion_errors` and `run_virtio_accel_completion_lines`
    functions are also byte-identical to that head: five fresh, separately
    acknowledged mouse moves remain at `kernel/src/test_harness.rs:23486`.
    No claim of test-kernel binary equality across the entire rebase is made.

The previously closed TX and accelerator controls remain discriminating:
`completion_line_counts` and the full `completion_controls` module are
byte-identical to the reviewed head. All three host replay tests passed
again, as did the completion-line-count test. Reversed replay is still
rejected by the passing admission regression test.

## (12) — WITHDRAWN, documentation confirmed

`docs/THINK-2026-12-13-print-sites-followup.md:190` explicitly says none
of the host checks establishes absence of printing while a lock is held;
they read transcripts and injection lists, not source. At :193 it limits
the guest raw-bit hook to trace events and places a source scan in B-29.
`docs/BACKLOG.md:34` describes that source scan and explicitly says it is
not required for this PR by PM ruling. Read the note's other host-check
claims, the xtask checker/control code and the gate-plan addition: none
claims a source scan or general absence of prints under locks. The note
also explicitly retains lock-held printing at :278 and :379. Item 12 is
not reopened here.

## Validation and limits

Semantic-search health was unavailable; used direct reads and exact
searches. Ran offline: xtask `admission_` (2 passed),
`completion_controls` (3), `completion_line_counts` (1),
`gate_plan::tests` (13), and `serial-logic-tests` (7). The temporary
extra-event probe passed twice, establishing acceptance both appended and
inserted before the final clear-leg report; restored xtask afterward.
No kernel/image build, ELF hashing, QEMU, hardware, guest controls, CI
run, close gate or disk reclaim was performed. Only this RETURN is committed.

Cleanup: after pushing, ran cargo clean in the worker folder to remove this relay's build output; no throwaway checkout/worktree or output outside the worker folder was created, the temporary probe was removed, and pre-existing untracked content was left untouched.
