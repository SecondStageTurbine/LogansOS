<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 963 — print-sites follow-up re-check

Reviewer: atlas. Date: 2026-12-13. **All requested findings CLOSED as design corrections.**

Reviewed `5063fcdce785a199fdeead2448f8972691a2b539..d6cfee614f30546b479443d7b1f55b165ae39c90`
on `claude/print-sites-followup`, reading the exact latter commit's
`docs/THINK-2026-12-13-print-sites-followup.md` (the note). The note at
`5063fcdce` is byte-identical to the note read at `211118d43` for relay 954.
The range changes only that document. Main references below are pinned to
`4b4afe97ab794aef464209ab29197162ec881bd4`, the base of this RETURN branch.
This is the requested narrow re-check of relay 954 items 1, 3 and 4,
including the sequence-test obligation mapped in F; no implementation or
scenario execution is certified.

| Prior finding / obligation | Verdict | Note section |
|---|---|---|
| 1: fatal loss and ordinary force-kill distinction | CLOSED | A.2, "Loss on a fatal stop"; F |
| 1: trace-only sequence at every producer; FIFO unchanged | CLOSED; no producer missed | A.2, "Global order"; F |
| 1: replay before flush | CLOSED | A.2, "Flush order"; F |
| Sequence test: observed inversion; fixture-only gap-free claim | CLOSED | A.3, `admission_traces_seq`; F |
| 3: repeats-only boundary and atomic seen-bit claim | CLOSED | B.2; F |
| 3: driver-defined success and bounded failure classes | CLOSED | B.2/B.3; F |
| 4: unplug and fault-injection scope | CLOSED | B.3; F |
| 4: real traffic, list-empty barrier and halt-recovery exclusion | CLOSED | B.3; F |

**1. CLOSED — loss, producer coverage, ordering and flush scope are explicit.**

A.2:76–91 now states that panic-abort strands each affected invocation's
recorder: every recorded event can disappear, including those represented
by the omission summary, rather than at most eight events. Multiple
invocations may be stranded. It distinguishes diagnostic loss from
admission state. Main's abort profiles are `Cargo.toml:187` and `:190`;
the nonreturning panic handler is `kernel/src/panic.rs:28`, with its halt
at `:82`. Queue decisions mutate state independently of trace replay
(`kernel/src/ai/admission.rs:315`, `:338`, `:368`). Ordinary force-kill
does not discard the protected live caller's recorder: the admission
section spans `complete` at `admission.rs:278`, `:287`, `:288`, protection
is checked at `kernel/src/sched/scheduler.rs:1651`, and surviving syscall
frames reach the kill boundary at `:1722`. These are the distinctions
requested by relay 954.

A.2:93–115 specifies a separate `TRACE_SEQ`, exactly once per event while
holding `QUEUES`, carried across unlock where necessary. I enumerated all
seven direct producer call sites on main:

- `submit` Admit and Defer: `kernel/src/ai/admission.rs:146`, `:155`.
- `submit_and_park` Admit and Defer: `admission.rs:227`, `:235`.
- `complete` ADMITTED and failed-wake WITHDRAWN: `admission.rs:320`, `:338`.
- `cancel_pid` WITHDRAWN: `admission.rs:375`.

All are covered; **no producer missed**. The existing `NEXT_SEQ` at
`admission.rs:110` remains the submission allocator used before locking
at `:127` and `:191`; FIFO continues to compare `submit_seq` at
`kernel/src/ai/admission_policy.rs:100`. The proposed trace counter
therefore neither consumes FIFO numbers nor mistakes submission order
for locked decision order.

A.2:125–142 replaces the old `complete` unlock/flush/return tail
(`admission.rs:334`) with a result-producing inner closure. Recorder is
declared before guard, so closure exit drops guard, replays recorder,
then the outer call flushes. Both `?` exits (`admission.rs:300`, `:312`)
stay inside that closure. This resolves the formerly empty flush:
staging sets pending at `kernel/src/log/block_sink.rs:694`, and flushing
checks it at `:704`. Neither `cancel_pid` nor the destructor gains a
flush; main's trace helper is stage-only at `admission.rs:408`.
Recorder omission remains distinct from sink drops (`block_sink.rs:678`).

A.3:172–184 now requires a positive count of an actual inversion:
A pauses after unlock, B prints the larger sequence, then A prints.
Uniqueness and no gaps apply only to the nonfatal, nonoverflowing fixture;
production omission is explicitly excluded from that promise. The main
decision/wake serialization being exercised is `admission.rs:315` and
`:325`. This closes the test obligation without claiming the proposed
test has run.

**3. CLOSED — the examples match the algorithm and virtio failures remain visible by class.**

B.2:200–221 counts repeats only: one first occurrence plus repeats 1–8
gives nine detail lines; occurrence ten is repeat nine and owns the
suppression line. A single `fetch_or` returns the old seen bit and elects
the first-class printer; one repeat-counter transition from 8 to 9 owns
suppression, and saturation prevents reopening. I recomputed B.3's lists:
HID's 32 errors produce 11 lines, ECM RX's 16 errors produce 11, and
ECM TX's nine errors produce nine with no suppression. Each includes the
new code 6. The independent sites and unconditional totals correspond to
main's `kernel/src/drivers/usb/hid_keyboard.rs:359`,
`kernel/src/drivers/usb/hid_mouse.rs:314`, and
`kernel/src/drivers/usb/cdc_ecm.rs:644`, `:677`; these atomics and budgets
are proposed additions, not existing main enforcement.

B.2:231–248 uses the driver's complete `ok` predicate, matching
`kernel/src/drivers/accel/virtio_accel.rs:755`: descriptor id, status,
reported length and actual output slice length all participate. Every
`!ok` enters the failure throttle, matching the caller's Failed result
at `:771`. Five known failure statuses (`:1215`), status-zero malformed
completions, and unknown status form seven bounded classes. The first
occurrence promise is explicitly per class; status 257 after 256 need
not get another new-class line. B.3 includes malformed-length and unknown
status legs after success-budget exhaustion. Totals retain existing
semantics (`virtio_accel.rs:779`, `:781`), independent of saturating print
budgets. The correction closes the prior status-zero failure schedule.

**4. CLOSED — emulator evidence and scenario scope are appropriately limited.**

B.3:265–280 claims unplug proves hotplug only and may cancel transfers
without delivering class-driver error completions. Main pins QEMU
v10.2.3 at `Dockerfile:48`. Rechecked that version's
[xHCI detach path](https://github.com/qemu/qemu/blob/v10.2.3/hw/usb/hcd-xhci.c#L2257-L2275):
detach passes report code zero; the
[transfer cancellation path](https://github.com/qemu/qemu/blob/v10.2.3/hw/usb/hcd-xhci.c#L1118-L1128)
reports only a nonzero code. The former unplug counterexample is now
acknowledged. The narrower claim is absence of a supported HMP injection
knob on normal data pipes. Unsupported requests can still STALL in the
[HID model](https://github.com/qemu/qemu/blob/v10.2.3/hw/usb/dev-hid.c#L620-L657)
and [network model](https://github.com/qemu/qemu/blob/v10.2.3/hw/usb/dev-network.c#L1167-L1200);
that does not establish an error-injection facility on the live pipes.

B.3:282–312 requires real traffic while consuming the injection list,
a printed list-empty barrier, then separately counted fresh traffic.
It explicitly excludes device-side halt state and the existing HID/ECM
halt-recovery gap. Checked main: keyboard/mouse repost after error at
`kernel/src/drivers/usb/hid_keyboard.rs:362` and
`kernel/src/drivers/usb/hid_mouse.rs:317`; ECM RX reposts at
`kernel/src/drivers/usb/cdc_ecm.rs:681`, while TX recycles to `tx_free`
at `:647`. Ordinary xHCI submit enqueues/rings at
`kernel/src/drivers/usb/xhci.rs:2038`; it does not clear a halt. The
neutral recovery routine is storage-gated at
`kernel/src/drivers/usb/host.rs:258`, with its storage caller at
`kernel/src/drivers/usb/msc.rs:272`; no HID/ECM recovery call was found.
The lower helper's additional mt7601u gate (`xhci.rs:2149`) remains
accurately distinguished. Passing decode-rewrite scenarios would prove
error-branch and subsequent traffic behavior, not real halt recovery.

Pitfall consultation: C is present. Its CP-71 stage-only rule matches
`admission.rs:408`; CP-111's Copy-only recorder distinction matches
`docs/concurrency-pitfalls.md:156`. C retains CP-115 slow-print exposure
for completion sites and DEFERRED (`concurrency-pitfalls.md:159`), and
CP-2/3 count-versus-time limits (`:48`, `:49`). Its CP-9/11 ordering
claim (`:55`, `:57`) now has the separate locked trace allocator and an
observed-inversion discriminator. No new prior-art failure in this scope.

Ran: fetch, standing dispatch/queue and prior RETURN reads; exact range
and rebased-note comparison; line-numbered main/note reads; producer and
recovery-call searches; pinned upstream QEMU source inspection; manual
throttle-list arithmetic; RETURN scope, whitespace and privacy checks.
Semantic search was unavailable; used direct file reads.
Did not build, run QEMU, execute host/kernel tests, measure text/storage,
run a close-gate or reclaim disk. Scenario results remain proposed; no
Seat J execution report is presented as my own. Only this RETURN changes.

Cleanup: no throwaway checkouts/worktrees or build outputs were created; nothing removed.
